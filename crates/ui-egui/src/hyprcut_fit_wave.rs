//! The waveform of fitted music (Fit music polish; Jesper Makes fork, 16 Dec 2026).
//!
//! One look for a fitted clip wherever it is drawn: in the fit lane and closed on the timeline.
//! Each column of pixels shows two layers, mirrored about the middle: the loudest moment (the
//! peak, faint) and the mean level (solid, in the shade of the piece it belongs to). The mean is
//! what shows the beats; a loud master drawn by its peaks alone is one solid block, which is what
//! the closed clip drew until now.
//!
//! The columns are cached per clip and only made again when the clip, its pieces, the zoom, the
//! scroll or the film change, so the cabin film's long timeline stays fast.
//!
//! Hook: `panels/timeline/waveforms.rs` ([`closed`], one line); the lane (`hyprcut_fit_lane.rs`)
//! draws its pieces with [`columns`] and [`paint`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use egui::{Color32, Rect, pos2};
use filmcraft_project::TrackItem;
use filmcraft_time::Tick;

use crate::FilmcraftApp;
use crate::hyprcut::{enabled, palette};
use crate::hyprcut_fit_data::Piece;
use crate::hyprcut_timeline::wash;

/// Waveform peaks: one (min, max) per 256 samples at 48 kHz.
pub const PEAKS_PER_SECOND: f64 = 48_000.0 / 256.0;

/// One column of pixels: the mean and the peak level (0 to 1, drawn height) and the piece it
/// shows (255: none).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Col {
    pub mean: f32,
    pub peak: f32,
    pub piece: u8,
}

/// The display gain of a peak list: scaled to the loud end of the track (its 98th percentile
/// peak), not its single loudest sample, so a quiet track with one spike still draws a shape.
/// Cached by the list's address.
pub fn gain_of(peaks: &Arc<Vec<(f32, f32)>>) -> f32 {
    let k = Arc::as_ptr(peaks) as usize;
    if let Some(g) = CACHE.with(|c| c.borrow().gain.get(&k).copied()) {
        return g;
    }
    let mut all: Vec<f32> = peaks.iter().map(|(a, b)| a.abs().max(b.abs())).collect();
    let n = (all.len() * 98 / 100).min(all.len().saturating_sub(1));
    let loud = if all.is_empty() { 1.0 } else { *all.select_nth_unstable_by(n, f32::total_cmp).1 };
    let g = (1.0 / loud.max(1e-6)).min(8.0);
    CACHE.with(|c| c.borrow_mut().gain.insert(k, g));
    g
}

/// The mean and the peak (0 to 1, drawn height) of the sound between source seconds `a` and `b`.
pub fn levels(peaks: &[(f32, f32)], a: f64, b: f64, gain: f32) -> (f32, f32) {
    let i0 = (a.max(0.0) * PEAKS_PER_SECOND) as usize;
    let i1 = ((b.max(0.0) * PEAKS_PER_SECOND) as usize).max(i0 + 1);
    let (sum, top, n) = peaks.iter().skip(i0).take(i1 - i0).fold((0f32, 0f32, 0u32), |(s, t, n), (lo, hi)| {
        let v = lo.abs().max(hi.abs());
        (s + v, t.max(v), n + 1)
    });
    let shape = |x: f32| (x * gain).clamp(0.0, 1.0).powf(1.3);
    (shape(sum / n.max(1) as f32), shape(top))
}

/// The piece heard at film time `t`.
pub fn piece_at(pieces: &[Piece], t: f64) -> Option<(usize, &Piece)> {
    let i = pieces.partition_point(|p| p.film <= t).checked_sub(1)?;
    pieces.get(i).filter(|p| t < p.film + p.len + 1e-9).map(|p| (i, p))
}

/// The columns of `pieces` from screen `xa` to `xb` (`x_to_t`: film seconds at a screen x),
/// each scaled by `volume` at its film time.
pub fn columns(pieces: &[Piece], xa: f32, xb: f32, x_to_t: &dyn Fn(f32) -> f64, peaks: &[(f32, f32)], gain: f32, volume: &dyn Fn(f64) -> f32) -> Vec<Col> {
    let n = (xb - xa).max(0.0) as usize;
    (0..n)
        .map(|i| {
            let x = xa + i as f32;
            let (t0, t1) = (x_to_t(x), x_to_t(x + 1.0));
            match piece_at(pieces, t0) {
                Some((k, p)) => {
                    let s0 = p.source + (t0 - p.film);
                    let s1 = s0 + (t1 - t0).max(1.0 / PEAKS_PER_SECOND);
                    let v = volume(t0).clamp(0.0, 4.0);
                    let (mean, peak) = levels(peaks, s0, s1, gain);
                    Col { mean: (mean * v).min(1.0), peak: (peak * v).min(1.0), piece: k.min(254) as u8 }
                }
                None => Col { piece: 255, ..Col::default() },
            }
        })
        .collect()
}

/// Paint `cols` from screen `xa` in `area`, mirrored about its middle: the peak faint, the mean
/// solid, in `color` of each column's piece. One mesh.
pub fn paint(p: &egui::Painter, cols: &[Col], xa: f32, area: Rect, color: &dyn Fn(u8) -> Color32) {
    let mut mesh = egui::Mesh::default();
    let mid = area.center().y;
    let half = area.height() / 2.0;
    for (i, c) in cols.iter().enumerate() {
        if c.piece == 255 {
            continue;
        }
        let x = xa + i as f32;
        let col = color(c.piece);
        let (hp, hm) = (c.peak * half, c.mean * half);
        if hp > 0.4 {
            mesh.add_colored_rect(Rect::from_min_max(pos2(x, mid - hp), pos2(x + 1.0, mid + hp)), wash(col, 0.32 * f32::from(col.a()) / 255.0));
        }
        if hm > 0.4 {
            mesh.add_colored_rect(Rect::from_min_max(pos2(x, mid - hm), pos2(x + 1.0, mid + hm)), col);
        }
    }
    p.add(mesh);
}

#[derive(Default)]
struct Caches {
    /// Per clip: (what the columns depend on, the columns).
    closed: HashMap<u64, (u64, Rc<Vec<Col>>)>,
    gain: HashMap<usize, f32>,
}

thread_local! {
    static CACHE: RefCell<Caches> = RefCell::new(Caches::default());
}

/// Hook, `panels/timeline/waveforms.rs`: draw a fitted (or fitting) music clip's waveform as its
/// pieces, the mean and peak look, in `area` (the clip's waveform zone, `clip` the visible part).
/// False for any other clip, which keeps the stock waveform.
pub fn closed(app: &FilmcraftApp, p: &egui::Painter, it: &TrackItem, area: Rect, clip: Rect, peaks: &Arc<Vec<(f32, f32)>>, tint: Color32) -> bool {
    if !enabled() {
        return false;
    }
    let Some(ps) = crate::hyprcut_timeline::fitted_pieces(it) else { return false };
    if ps.is_empty() || area.width() < 1.0 {
        return false;
    }
    let start = it.start;
    let pieces: Vec<Piece> = ps.iter().map(|(at, q)| Piece { source: q.src.seconds(), len: q.len.seconds(), film: (start + *at).seconds() }).collect();
    let xa = clip.min.x.floor();
    let xb = clip.max.x.ceil();
    // film seconds at a screen x: the clip's body maps its duration across the area's width
    let (x0, w) = (area.min.x - 1.0, (area.width() + 2.0).max(1.0));
    let dur = it.duration.seconds();
    let x_to_t = |x: f32| start.seconds() + f64::from((x - x0) / w) * dur;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (xa.to_bits(), xb.to_bits(), x0.to_bits(), w.to_bits(), it.start.0, it.duration.0, Arc::as_ptr(peaks) as usize, app.session.revision).hash(&mut h);
    for q in &pieces {
        (q.source.to_bits(), q.len.to_bits(), q.film.to_bits()).hash(&mut h);
    }
    let key = h.finish();
    let cols = match CACHE.with(|c| c.borrow().closed.get(&it.id.0).cloned()) {
        Some((k, cols)) if k == key => cols,
        _ => {
            let gain = gain_of(peaks);
            let volume = |t: f64| crate::panels::timeline_volume::gain_at(it, Tick::from_seconds_f64(t));
            let cols = Rc::new(columns(&pieces, xa, xb, &x_to_t, peaks, gain, &volume));
            CACHE.with(|c| {
                let mut c = c.borrow_mut();
                // the clips drawn lately; a film with hundreds of fitted clips does not grow it for good
                if c.closed.len() > 256 {
                    c.closed.clear();
                }
                c.closed.insert(it.id.0, (key, cols.clone()));
            });
            cols
        }
    };
    let pal = palette();
    let shaded = crate::hyprcut_timeline::fitted_wave_in_shades();
    let p = p.with_clip_rect(clip);
    paint(&p, &cols, xa, area.shrink2(egui::vec2(0.0, 1.0)), &|k| {
        if shaded { wash(crate::hyprcut_fit_lane::shade(pal, k as usize), f32::from(tint.a()) / 255.0) } else { tint }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_fit_wave_mean_shows_the_beat_where_the_peak_is_a_block() {
        // a loud master: every bucket peaks near full scale, but a beat every 0.5 s is louder on
        // average than what lies between
        let n = (4.0 * PEAKS_PER_SECOND) as usize;
        let peaks: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let t = i as f64 / PEAKS_PER_SECOND;
                let on = (t % 0.5) < 0.1;
                if on || i % 3 == 0 { (-0.95, 0.95) } else { (-0.2, 0.2) }
            })
            .collect();
        let ps = [Piece { source: 0.0, len: 4.0, film: 0.0 }];
        // one column per 0.05 s
        let cols = columns(&ps, 0.0, 80.0, &|x| f64::from(x) * 0.05, &peaks, 1.0, &|_| 1.0);
        let on: Vec<&Col> = cols.iter().enumerate().filter(|(i, _)| (*i as f64 * 0.05) % 0.5 < 0.05).map(|(_, c)| c).collect();
        let off: Vec<&Col> = cols.iter().enumerate().filter(|(i, _)| (*i as f64 * 0.05) % 0.5 >= 0.2).map(|(_, c)| c).collect();
        let mean = |v: &[&Col], f: fn(&Col) -> f32| v.iter().map(|c| f(c)).sum::<f32>() / v.len() as f32;
        assert!(mean(&on, |c| c.mean) > mean(&off, |c| c.mean) + 0.2, "the mean rises on the beat");
        assert!((mean(&on, |c| c.peak) - mean(&off, |c| c.peak)).abs() < 0.1, "where the peak alone is a flat block");
        assert!(cols.iter().all(|c| c.mean <= c.peak + 1e-6), "the mean sits inside the peak");
    }

    #[test]
    fn hyprcut_fit_wave_follows_the_pieces_and_the_volume() {
        // source: silence for 10 s, then loud
        let n = (20.0 * PEAKS_PER_SECOND) as usize;
        let peaks: Vec<(f32, f32)> = (0..n).map(|i| if i as f64 / PEAKS_PER_SECOND < 10.0 { (0.0, 0.0) } else { (-0.8, 0.8) }).collect();
        // piece 1 plays the silence, piece 2 jumps into the loud part
        let ps = [Piece { source: 0.0, len: 2.0, film: 0.0 }, Piece { source: 12.0, len: 2.0, film: 2.0 }];
        let cols = columns(&ps, 0.0, 40.0, &|x| f64::from(x) * 0.1, &peaks, 1.0, &|_| 1.0);
        assert!(cols[5].mean < 0.01 && cols[5].piece == 0);
        assert!(cols[25].mean > 0.5 && cols[25].piece == 1, "after the joint the waveform shows what piece 2 plays");
        let quiet = columns(&ps, 0.0, 40.0, &|x| f64::from(x) * 0.1, &peaks, 1.0, &|_| 0.25);
        assert!(quiet[25].mean < cols[25].mean, "the clip's volume shows");
    }
}
