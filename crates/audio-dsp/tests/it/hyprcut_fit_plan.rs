//! Hyprcut's Fit music planner (`hyprcut_fit_plan`) on generated music with a clear bar: joints
//! jump whole bars, never a beat or two, keep the level, and a far stretch stays out of the intro.

use filmcraft_audio_dsp::remix::{self, Analysis, Params, Plan};

pub(crate) const SR: u32 = 22_050;
const BPM: f64 = 120.0;

/// Samples per beat.
pub(crate) fn beat() -> f64 {
    f64::from(SR) * 60.0 / BPM
}

/// 4/4 music: a loud kick on every downbeat, a soft tick on the other three beats, a bass note per
/// beat and a chord per bar, the chords `roots` (semitones above A3) over and over; `gain(bar)`
/// scales each bar.
pub(crate) fn song(bars: usize, roots: &[i32], gain: impl Fn(usize) -> f32) -> Vec<f32> {
    let b = beat();
    let n = (bars as f64 * 4.0 * b).round() as usize;
    let mut x = vec![0f32; n];
    let mut rng = 0x2545_f491u32;
    let mut noise = move || {
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (rng >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    };
    let tau = std::f64::consts::TAU;
    for bar in 0..bars {
        let g = gain(bar);
        let root = roots[bar % roots.len()];
        for q in 0..4 {
            let start = ((bar * 4 + q) as f64 * b).round() as usize;
            let end = (((bar * 4 + q + 1) as f64) * b).round().min(n as f64) as usize;
            let bass = 110.0 * 2f64.powf(f64::from(root) / 12.0);
            for i in start..end {
                let t = (i - start) as f64 / f64::from(SR);
                let mut v = 0.0;
                // chord pad
                for st in [root, root + 4, root + 7] {
                    v += 0.05 * (tau * 220.0 * 2f64.powf(f64::from(st) / 12.0) * i as f64 / f64::from(SR)).sin();
                }
                v += 0.15 * (-t * 3.0).exp() * (tau * bass * t).sin();
                if q == 0 {
                    // the downbeat's kick
                    let f = 50.0 + 90.0 * (-t * 25.0).exp();
                    v += 0.9 * (-t * 8.0).exp() * (tau * f * t).sin();
                }
                let mut s = v as f32;
                if t < 0.05 {
                    s += if q == 0 { 0.3 } else { 0.12 } * (-(t as f32) * 60.0).exp() * noise();
                }
                x[i] += g * s;
            }
        }
    }
    x
}

pub(crate) fn analyse(x: &[f32]) -> Analysis {
    remix::analyze(&[x], SR).expect("the generated music has a beat")
}

/// The same analysis without our features: the stock planner plans it.
fn stock(a: &Analysis) -> Analysis {
    Analysis { fit: Default::default(), ..a.clone() }
}

fn plan(a: &Analysis, seconds: f64) -> Plan {
    remix::plan(a, (seconds * f64::from(SR)) as i64, Params::default()).expect("plan")
}

/// Each joint's jump in bars of the generated music (source distance from where it leaves to
/// where it continues).
fn jumps_in_bars(p: &Plan) -> Vec<f64> {
    p.cuts().iter().map(|(out, inn)| (inn - out) as f64 / (4.0 * beat())).collect()
}

fn whole(bars: f64) -> bool {
    // within a quarter of a beat of a whole number of bars
    (bars - bars.round()).abs() * 4.0 < 0.25
}

/// dB of the mean square of `x[s .. s + n]`.
fn level(x: &[f32], s: i64, n: i64) -> f32 {
    let s = s.clamp(0, x.len() as i64) as usize;
    let e = (s + n.max(0) as usize).min(x.len());
    let v = &x[s..e];
    let ms = v.iter().map(|a| f64::from(*a) * f64::from(*a)).sum::<f64>() / v.len().max(1) as f64;
    (10.0 * (ms + 1e-12).log10()) as f32
}

/// Four bars before the chords come round again.
pub(crate) const PROGRESSION: [i32; 4] = [0, 5, 7, 3];

const TARGETS: [f64; 8] = [12.0, 20.0, 30.0, 41.0, 55.0, 70.0, 90.0, 130.0];

#[test]
fn joints_jump_whole_bars() {
    let x = song(24, &PROGRESSION, |_| 1.0); // 48 s
    let a = analyse(&x);
    assert_eq!(a.fit.bar_beats, 4, "a loud downbeat every four beats is a 4/4 bar");
    let (mut ours, mut theirs, mut joints) = (0, 0, 0);
    for secs in TARGETS {
        let p = plan(&a, secs);
        assert_eq!(p, plan(&a, secs), "deterministic");
        let jumps = jumps_in_bars(&p);
        let (last, before) = jumps.split_last().expect("a fit has a joint");
        for j in before {
            assert!(whole(*j), "{secs} s: a joint before the last jumps {j:.2} bars");
        }
        // the last joint may give up the bar for the length, but not the half bar
        assert!(whole(*last) || whole(2.0 * last), "{secs} s: the last joint jumps {last:.2} bars");
        ours += jumps.iter().filter(|j| whole(**j)).count();
        theirs += jumps_in_bars(&plan(&stock(&a), secs)).iter().filter(|j| whole(**j)).count();
        joints += jumps.len();
    }
    assert!(ours > theirs, "whole-bar joints: ours {ours}, stock {theirs}");
    assert!(ours * 4 >= joints * 3, "{ours} of {joints} joints jump whole bars");
}

#[test]
fn no_joint_skips_or_repeats_a_beat_or_two() {
    let x = song(24, &PROGRESSION, |_| 1.0);
    let a = analyse(&x);
    let len = a.len as f64 / f64::from(SR);
    let b = beat() / f64::from(SR);
    // near the source length, where the stock planner splits a few beats over two joints
    let mut targets: Vec<f64> = [5.0, 6.5, 7.0, 9.0, 11.5, 14.0].iter().flat_map(|k| [len - k * b, len + k * b]).collect();
    targets.extend(TARGETS);
    for secs in targets {
        let p = plan(&a, secs);
        assert!((p.len() as f64 / f64::from(SR) - secs).abs() <= b, "{secs} s: the plan is more than a beat off");
        for j in jumps_in_bars(&p) {
            assert!(j.abs() > 0.9, "{secs} s: a joint jumps {:.2} beats", j * 4.0);
        }
    }
}

#[test]
fn level_after_a_joint_matches_what_the_source_would_have_played() {
    // one chord throughout, every other two bars at -14 dB: similarity alone cannot tell them apart
    let x = song(24, &[0], |bar| if (bar / 2) % 2 == 0 { 1.0 } else { 0.2 }); // 48 s
    let a = analyse(&x);
    // over a bar, so the kick on the downbeat does not count as a level change
    let n = (4.0 * beat()) as i64;
    let worst = |p: &Plan| p.cuts().iter().map(|(out, inn)| (level(&x, *inn, n) - level(&x, *out, n)).abs()).fold(0f32, f32::max);
    let (mut ours, mut theirs) = (0f32, 0f32);
    // targets two joints can reach with jumps of whole four-bar blocks (the level pattern repeats
    // every four bars, 8 s)
    for secs in [16.0, 24.0, 32.0, 64.0, 72.0, 80.0, 96.0] {
        let w = worst(&plan(&a, secs));
        assert!(w < 3.0, "{secs} s: the level after a joint is {w:.1} dB off what the source would have played");
        ours = ours.max(w);
        theirs = theirs.max(worst(&plan(&stock(&a), secs)));
    }
    assert!(ours < theirs, "worst level step: ours {ours:.1} dB, stock {theirs:.1} dB");
}

#[test]
fn a_far_stretch_stays_out_of_the_intro() {
    let x = song(16, &PROGRESSION, |_| 1.0); // 32 s
    let a = analyse(&x);
    let intro = (2.0 * 4.0 * beat()) as i64;
    for secs in [70.0, 96.0, 120.0] {
        let p = plan(&a, secs);
        for (_, inn) in p.cuts() {
            assert!(inn >= intro, "{secs} s: a joint goes back to {:.1} s, inside the first two bars", inn as f64 / f64::from(SR));
        }
        assert!((p.len() as f64 / f64::from(SR) - secs).abs() <= beat() / f64::from(SR));
    }
}

#[test]
fn damaged_features_fall_back_or_stay_in_bounds() {
    let x = song(24, &PROGRESSION, |_| 1.0);
    let a = analyse(&x);
    let target = (30.0 * f64::from(SR)) as i64;
    let stock_plan = remix::plan(&stock(&a), target, Params::default());
    // features that do not match the beats, or a nonsense bar, leave the plan to the stock planner
    let mut short = a.clone();
    short.fit.level_db.pop();
    assert_eq!(remix::plan(&short, target, Params::default()), stock_plan);
    for bar in [0, 1, 17, usize::MAX] {
        let mut odd = a.clone();
        odd.fit.bar_beats = bar;
        assert_eq!(remix::plan(&odd, target, Params::default()), stock_plan, "bar {bar}");
    }
    // levels that are not numbers still give a playable plan inside the length promise
    let mut nan = a.clone();
    nan.fit.level_db.iter_mut().step_by(3).for_each(|v| *v = f32::NAN);
    nan.fit.level_db[5] = f32::INFINITY;
    let p = remix::plan(&nan, target, Params::default()).expect("plan");
    assert!(p.is_playable() && (p.len() - target).abs() <= a.period as i64);
    // huge targets end at the joint limit instead of running on
    for huge in [1 << 50, i64::MAX / 2, i64::MAX] {
        let _ = remix::plan(&a, huge, Params::default());
    }
}
