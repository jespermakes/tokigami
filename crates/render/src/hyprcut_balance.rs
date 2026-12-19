//! Hyprcut: auto balance. From one ungraded frame, the Temperature, Tint and Exposure of Color
//! Grading's Basic Correction that take the colour cast off and use the brightness range.
//!
//! Our own method, no learning involved:
//!
//! 1. The frame is downsampled (at most 96 px wide) and read in Oklab, where (a, b) are the colour
//!    axes and (0, 0) is grey.
//! 2. The pixels that should be white or grey are guessed: bright and with little colour (a white
//!    wall, snow, paper, a grey floor in the light). A cast moves those away from grey together,
//!    so the guess is made twice: first near grey, then near where the first group's mean sits.
//!    Only the bright end counts: in the mid tones pale wood and dust look just like grey with a
//!    warm cast, and counting them turned his workshop shots blue (door short, 14 Dec 2026).
//!    When under 3 % of the picture qualifies there is nothing to hold on to, and the white
//!    balance is left alone: only Exposure is answered, and the answer says so.
//!    The same when the group leans green: outdoors the sky is blown out and the bright, pale
//!    part left over is grass and leaves, which are green things, not white things in green
//!    light. Balancing on them turned the cabin film's field shots pink (14 Dec 2026).
//! 3. Temperature and Tint are solved so that the mean (a, b) of those pixels lands on grey, by
//!    Gauss-Newton with numerical derivatives through the real Color Grading code
//!    ([`crate::effects::apply`]), so the result is two ordinary slider values.
//!    A warm cast is only half taken off (Jesper, 14 Dec 2026): the full answer made the
//!    workshop's cream wall white and took the warm light out of a wood shop. A cool or green
//!    cast is taken off whole. Tint gets a short leash: light differs along warm and cool, and a
//!    large green or magenta answer is a coloured thing mistaken for a cast.
//! 4. Exposure: when the brightest 1 % of the balanced picture sits under 70 % of white, the
//!    picture is lifted until it reaches 80 %, by one stop at most. A picture is never darkened.
//!
//! One hook: `lib.rs` declares the module.

use filmcraft_project::{EffectInstance, ParamValue};
use filmcraft_time::Tick;

use crate::Image;
use crate::color_match::{oklab, shrink};
use crate::effects::{FxCtx, apply};

const EFFECT: &str = "lumetri";
/// Lightness range (Oklab L) a pixel must be in to count: bright, not blown.
const LIGHT: std::ops::Range<f32> = 0.6..0.96;
/// How far from the group's centre in (a, b) a pixel may sit and still count as "should be grey".
const NEAR: f32 = 0.035;
/// The share of the picture that must qualify before the grey guess is trusted.
const ENOUGH: f32 = 0.03;
/// The sliders' useful range for an automatic answer (they go to ±100).
const LIMIT: f32 = 40.0;
/// The same for Tint.
const TINT_LIMIT: f32 = 12.0;
/// Oklab hue (degrees) of a cast that is taken for grass and leaves: from yellow-green to green.
const GREEN: std::ops::Range<f32> = 100.0..190.0;
/// A cast smaller than this has no direction worth judging.
const FAINT: f32 = 0.008;
/// The share of a warm cast that is taken off (a cooling Temperature answer is scaled by this).
const WARM_TAKEN_OFF: f32 = 0.5;

/// The answer of [`solve`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    pub temperature: f32,
    pub tint: f32,
    /// Stops.
    pub exposure: f32,
    /// False when the picture had too little white or grey: Temperature and Tint are then 0.
    pub found_grey: bool,
    /// True when bright pale pixels were found but they lean green (grass, leaves): not trusted,
    /// so `found_grey` is false.
    pub green: bool,
    /// Distance of the "should be grey" pixels from grey before and after, in Oklab (a, b).
    pub cast_before: f32,
    pub cast_after: f32,
}

fn neutral_grade() -> Option<EffectInstance> {
    filmcraft_project::find_effect(EFFECT).map(filmcraft_project::EffectDef::instance)
}

fn with(base: &EffectInstance, temperature: f32, tint: f32, exposure: f32) -> EffectInstance {
    let mut e = base.clone();
    for (id, value) in [("temperature", temperature), ("tint", tint), ("exposure", exposure)] {
        let value = ParamValue::Float(value as f64);
        let param = e.params.entry(id.to_string()).or_insert_with(|| filmcraft_project::Param::new(value.clone()));
        param.keyframes.clear();
        param.value = value;
    }
    e
}

fn graded(img: &Image, e: &EffectInstance) -> Image {
    let mut out = img.clone();
    let scale = out.w as f32 / 1920.0;
    let cx = FxCtx {
        t: Tick::ZERO,
        px_scale: scale,
        mask_scale: scale,
        seconds: 0.0,
        timecode: "",
        clip_name: "",
        project: None,
        env: None,
        frame_rate: 24.0,
        working: filmcraft_color::WorkingSpace::Rec709,
    };
    apply(&mut out, e, &cx);
    out
}

/// The straight (not premultiplied) colour of pixel `i`, or nothing where the picture is clear.
fn colour(img: &Image, i: usize) -> Option<[f32; 3]> {
    let p = img.px.get(i * 4..i * 4 + 4)?;
    (p[3] > 0.5).then(|| [p[0] / p[3], p[1] / p[3], p[2] / p[3]])
}

/// Mean (a, b) of the pixels in `which`.
fn mean_ab(img: &Image, which: &[usize]) -> [f32; 2] {
    let mut sum = [0f64; 2];
    let mut n = 0f64;
    for lab in which.iter().filter_map(|i| colour(img, *i)).map(oklab) {
        sum[0] += lab[1] as f64;
        sum[1] += lab[2] as f64;
        n += 1.0;
    }
    if n == 0.0 { [0.0, 0.0] } else { [(sum[0] / n) as f32, (sum[1] / n) as f32] }
}

/// The pixels that should be grey, and whether there were enough of them to trust.
fn should_be_grey(img: &Image) -> (Vec<usize>, bool) {
    let lab: Vec<(usize, [f32; 3])> = (0..img.w * img.h).filter_map(|i| colour(img, i).map(|c| (i, oklab(c)))).filter(|(_, l)| LIGHT.contains(&l[0])).collect();
    let near = |centre: [f32; 2], reach: f32| -> Vec<usize> {
        lab.iter().filter(|(_, l)| (l[1] - centre[0]).hypot(l[2] - centre[1]) < reach).map(|(i, _)| *i).collect()
    };
    let first = near([0.0, 0.0], 0.06);
    let grey = near(mean_ab(img, &first), NEAR);
    let enough = grey.len() as f32 >= ENOUGH * (img.w * img.h) as f32;
    (grey, enough)
}

/// The brightness (linear, 1.0 is white) under which 99 % of the picture lies.
fn bright_end(img: &Image) -> Option<f32> {
    let mut y: Vec<f32> = (0..img.w * img.h).filter_map(|i| colour(img, i)).map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).collect();
    if y.is_empty() {
        return None;
    }
    y.sort_by(f32::total_cmp);
    y.get((y.len() - 1) * 99 / 100).copied()
}

/// The balance for `frame`, the shot's picture with no grade on it. Nothing when the frame has no
/// picture to judge by (clear, or black).
pub fn solve(frame: &Image) -> Option<Balance> {
    let img = shrink(frame, 96);
    let base = neutral_grade()?;
    if bright_end(&img)? < 0.02 {
        return None;
    }
    let (grey, enough) = should_be_grey(&img);
    let lean = mean_ab(&img, &grey);
    let green = enough && lean[0].hypot(lean[1]) > FAINT && GREEN.contains(&lean[1].atan2(lean[0]).to_degrees().rem_euclid(360.0));
    let found_grey = enough && !green;
    let cast = |x: [f32; 2]| mean_ab(&graded(&img, &with(&base, x[0], x[1], 0.0)), &grey);
    let size = |r: [f32; 2]| r[0].hypot(r[1]);
    let mut x = [0f32; 2];
    let mut r = cast(x);
    let cast_before = size(r);
    for _ in 0..if found_grey { 8 } else { 0 } {
        let h = 2.0;
        let (rt, ri) = (cast([x[0] + h, x[1]]), cast([x[0], x[1] + h]));
        let j = [[(rt[0] - r[0]) / h, (ri[0] - r[0]) / h], [(rt[1] - r[1]) / h, (ri[1] - r[1]) / h]];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-12 {
            break;
        }
        let step = [-(j[1][1] * r[0] - j[0][1] * r[1]) / det, -(j[0][0] * r[1] - j[1][0] * r[0]) / det];
        // take the step, or the largest part of it that brings the cast down
        let mut part = 1.0;
        let mut moved = false;
        while part > 0.1 {
            let next = [(x[0] + step[0] * part).clamp(-LIMIT, LIMIT), (x[1] + step[1] * part).clamp(-TINT_LIMIT, TINT_LIMIT)];
            let rn = cast(next);
            if size(rn) < size(r) {
                (x, r, moved) = (next, rn, true);
                break;
            }
            part /= 2.0;
        }
        if !moved || size(r) < 5e-4 {
            break;
        }
    }
    if x[0] < 0.0 {
        x[0] *= WARM_TAKEN_OFF;
        r = cast(x);
    }
    let (temperature, tint) = ((x[0] * 10.0).round() / 10.0, (x[1] * 10.0).round() / 10.0);
    let top = bright_end(&graded(&img, &with(&base, temperature, tint, 0.0)))?;
    let exposure = if top < 0.7 { ((0.8 / top.max(1e-4)).log2().min(1.0) * 100.0).round() / 100.0 } else { 0.0 };
    Some(Balance { temperature, tint, exposure, found_grey, green, cast_before, cast_after: size(r) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey ramp over the left two thirds and warm wood colour on the right, every pixel
    /// multiplied by `gain` (a cast, or a darker exposure).
    fn picture(gain: [f32; 3]) -> Image {
        let (w, h) = (96, 54);
        let mut px = Vec::with_capacity(w * h * 4);
        for _ in 0..h {
            for x in 0..w {
                let c = if x < 64 {
                    let v = 0.08 + 0.8 * x as f32 / 64.0;
                    [v, v, v]
                } else {
                    [0.55, 0.30, 0.12]
                };
                px.extend([c[0] * gain[0], c[1] * gain[1], c[2] * gain[2], 1.0]);
            }
        }
        Image { w, h, px }
    }

    #[test]
    fn a_cast_is_taken_off_the_greys_and_the_wood_does_not_steer_it() {
        let cool = solve(&picture([0.8, 1.0, 1.25])).unwrap();
        assert!(cool.found_grey, "the ramp is found as grey");
        assert!(cool.cast_after < cool.cast_before / 2.0, "{cool:?}");
        // a magenta cast is answered with green, on Tint's short leash: less, not gone
        let magenta = solve(&picture([1.12, 0.95, 1.12])).unwrap();
        assert!(magenta.tint < 0.0 && magenta.cast_after < magenta.cast_before, "{magenta:?}");
        // warm and cool casts are answered with opposite temperatures, and a warm one only in
        // part: some of the warmth stays, where the cool cast is taken off whole
        let (warm, cool) = (solve(&picture([1.25, 1.0, 0.8])).unwrap(), solve(&picture([0.8, 1.0, 1.25])).unwrap());
        assert!(warm.temperature < 0.0 && cool.temperature > 0.0, "{warm:?} {cool:?}");
        assert!(warm.cast_after < warm.cast_before, "{warm:?}");
        assert!(warm.cast_after > cool.cast_after && warm.temperature.abs() < cool.temperature.abs(), "{warm:?} {cool:?}");
    }

    #[test]
    fn a_balanced_bright_picture_is_left_nearly_alone() {
        let b = solve(&picture([1.0, 1.0, 1.0])).unwrap();
        assert!(b.temperature.abs() < 3.0 && b.tint.abs() < 3.0, "{b:?}");
        assert_eq!(b.exposure, 0.0, "{b:?}");
    }

    #[test]
    fn a_dark_picture_is_lifted_by_no_more_than_a_stop() {
        let b = solve(&picture([0.4, 0.4, 0.4])).unwrap();
        assert!(b.exposure > 0.0 && b.exposure <= 1.0, "{b:?}");
        let darker = solve(&picture([0.1, 0.1, 0.1])).unwrap();
        assert!(darker.exposure >= b.exposure && darker.exposure <= 1.0, "{darker:?}");
    }

    #[test]
    fn a_picture_with_nothing_white_or_grey_keeps_its_white_balance_and_says_so() {
        // all wood, with a cast: no grey to hold on to
        let (w, h) = (96, 54);
        let px: Vec<f32> = (0..w * h).flat_map(|_| [0.55 * 1.2, 0.30, 0.12 * 0.8, 1.0]).collect();
        let b = solve(&Image { w, h, px }).unwrap();
        assert!(!b.found_grey, "{b:?}");
        assert_eq!((b.temperature, b.tint), (0.0, 0.0), "the white balance is left alone");
    }

    #[test]
    fn bright_pale_green_is_grass_not_a_cast() {
        // a field under a blown-out sky: the only bright pale part is yellow-green
        let (w, h) = (96, 54);
        let px: Vec<f32> = (0..w * h).flat_map(|i| if i % w < 60 { [0.62, 0.70, 0.45, 1.0] } else { [0.10, 0.25, 0.05, 1.0] }).collect();
        let b = solve(&Image { w, h, px }).unwrap();
        assert!(b.green && !b.found_grey, "{b:?}");
        assert_eq!((b.temperature, b.tint), (0.0, 0.0), "the white balance is left alone");
        // and a warm cast on real grey is still a cast
        assert!(!solve(&picture([1.25, 1.0, 0.8])).unwrap().green);
    }

    #[test]
    fn black_and_clear_frames_have_no_answer() {
        let (w, h) = (96, 54);
        assert_eq!(solve(&Image { w, h, px: (0..w * h).flat_map(|_| [0.0, 0.0, 0.0, 1.0]).collect() }), None);
        assert_eq!(solve(&Image { w, h, px: vec![0.0; w * h * 4] }), None);
    }
}
