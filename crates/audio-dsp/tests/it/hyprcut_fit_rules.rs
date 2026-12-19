//! Fit music with marks (`hyprcut_fit_rules`, `hyprcut_fit_music`, `hyprcut_fit_render`) on
//! generated 4/4 music at 120 BPM: hit points land within a beat, kept stretches are never cut,
//! skipped ones never play, a moved joint stays, the choices differ and are all valid, the tempo
//! fix changes the bar, a fade ending starts on a downbeat, and a fade per joint renders.

use filmcraft_audio_dsp::hyprcut_fit_music::{self as music, Tempo};
use filmcraft_audio_dsp::hyprcut_fit_render::render_faded;
use filmcraft_audio_dsp::hyprcut_fit_rules::{self as rules, Ending, Fit, Hit, Rules};
use filmcraft_audio_dsp::remix::{self, Analysis, Params, Plan};

use crate::hyprcut_fit_plan::{PROGRESSION, SR, analyse, beat, song};

fn s(x: f64) -> i64 {
    (x * f64::from(SR)) as i64
}

fn secs(x: i64) -> f64 {
    x as f64 / f64::from(SR)
}

/// 48 s of music (24 bars).
fn music48() -> (Vec<f32>, Analysis) {
    let x = song(24, &PROGRESSION, |_| 1.0);
    let a = analyse(&x);
    (x, a)
}

fn fit(a: &Analysis, target: f64, r: &Rules) -> Result<Fit, rules::FitError> {
    rules::fit(a, s(target), Params::default(), r)
}

/// Where in the output source position `src` plays (each time).
fn plays_at(p: &Plan, src: i64) -> Vec<i64> {
    let mut out = 0;
    let mut v = Vec::new();
    for pc in &p.pieces {
        if pc.src <= src && src < pc.src + pc.len {
            v.push(out + src - pc.src);
        }
        out += pc.len;
    }
    v
}

fn within_a_beat(p: &Plan, target: f64) -> bool {
    (secs(p.len()) - target).abs() <= beat() / f64::from(SR)
}

#[test]
fn hit_points_land_within_a_beat() {
    let (_, a) = music48();
    let b = s(beat() / f64::from(SR));
    for (target, hits) in
        [(30.0, vec![(20.0, 10.0)]), (30.0, vec![(8.0, 4.0), (40.0, 24.0)]), (70.0, vec![(30.0, 50.0)]), (40.0, vec![(12.0, 14.0), (30.0, 25.0)])]
    {
        let r = Rules { hits: hits.iter().map(|&(src, out)| Hit { src: s(src), out: s(out) }).collect(), ..Rules::default() };
        let f = fit(&a, target, &r).unwrap_or_else(|e| panic!("{target} s with hits {hits:?}: {e}"));
        assert!(within_a_beat(&f.plan, target), "{target} s: the fit is {:.2} s", secs(f.plan.len()));
        assert!(f.plan.is_playable());
        for h in &r.hits {
            let at = plays_at(&f.plan, h.src);
            assert!(
                at.iter().any(|o| (o - h.out).abs() <= b),
                "{target} s: {:.1} s of the music plays at {at:?}, not within a beat of {:.1} s",
                secs(h.src),
                secs(h.out)
            );
        }
    }
    // the music from 40 s cannot play by 2 s, nor a hit outside the fit
    for (src, out) in [(40.0, 2.0), (10.0, 31.0)] {
        let r = Rules { hits: vec![Hit { src: s(src), out: s(out) }], ..Rules::default() };
        let e = fit(&a, 30.0, &r).expect_err("an impossible hit is refused");
        assert!(e.0.contains("hit point"), "the refusal names the hit point: {e}");
    }
}

#[test]
fn a_kept_stretch_is_never_cut_and_plays_whole() {
    let (_, a) = music48();
    let keep = (s(10.0), s(26.0));
    let r = Rules { keep: vec![keep], ..Rules::default() };
    for target in [25.0, 30.0, 40.0, 70.0, 90.0] {
        let f = fit(&a, target, &r).unwrap_or_else(|e| panic!("{target} s: {e}"));
        assert!(within_a_beat(&f.plan, target), "{target} s");
        for (from, to) in f.plan.cuts() {
            for x in [from, to] {
                assert!(!(keep.0 < x && x < keep.1), "{target} s: a joint at {:.2} s cuts the kept stretch", secs(x));
            }
        }
        assert!(f.plan.pieces.iter().any(|p| p.src <= keep.0 && p.src + p.len >= keep.1), "{target} s: the kept stretch plays whole");
    }
    // without the mark the same fits cut into it
    let cut = [25.0, 30.0, 40.0]
        .iter()
        .any(|&t| fit(&a, t, &Rules::default()).is_ok_and(|f| f.plan.cuts().iter().any(|&(x, y)| (keep.0 < x && x < keep.1) || (keep.0 < y && y < keep.1))));
    assert!(cut, "the test is only worth something if a plain fit would cut there");
    // too little room around a long kept stretch
    let r = Rules { keep: vec![(s(2.0), s(46.0))], ..Rules::default() };
    assert!(fit(&a, 20.0, &r).is_err(), "a 44 s kept stretch does not fit in 20 s");
}

#[test]
fn a_skipped_stretch_never_plays() {
    let (_, a) = music48();
    let skips = [(s(12.0), s(20.0)), (s(0.0), s(6.0)), (s(40.0), s(a.len as f64 / f64::from(SR)))];
    for (skip, ending) in skips.iter().flat_map(|&k| [(k, Ending::Own), (k, Ending::Fade(s(1.5)))]) {
        let r = Rules { skip: vec![skip], ending, ..Rules::default() };
        for target in [20.0, 30.0, 40.0, 70.0] {
            let f = fit(&a, target, &r).unwrap_or_else(|e| panic!("skip {:.0} to {:.0}, {ending:?}, {target} s: {e}", secs(skip.0), secs(skip.1)));
            assert!(within_a_beat(&f.plan, target), "{target} s");
            for p in &f.plan.pieces {
                // the crossfade reads half of it either side: well under a beat
                let (x, y) = (p.src, p.src + p.len);
                assert!(
                    y <= skip.0 + s(0.02) || x >= skip.1 - s(0.02),
                    "skip {:.0} to {:.0}, {target} s: a piece plays {:.2} to {:.2} s",
                    secs(skip.0),
                    secs(skip.1),
                    secs(x),
                    secs(y)
                );
            }
        }
    }
    let both = Rules { keep: vec![(s(10.0), s(20.0))], skip: vec![(s(15.0), s(25.0))], ..Rules::default() };
    assert!(fit(&a, 30.0, &both).expect_err("kept and skipped").0.contains("both"));
}

#[test]
fn a_moved_joint_stays_and_the_rest_replans() {
    let (_, a) = music48();
    let base = fit(&a, 30.0, &Rules::default()).expect("fit");
    let j = base.plan.joints().len() - 1;
    let pin = rules::moved_pin(&a, &base.plan, j, 1).expect("a bar later");
    let (from, to) = base.plan.cuts()[j];
    let r = rules::with_pin(&Rules::default(), from, to, pin, SR);
    let f = fit(&a, 30.0, &r).expect("the fit around the moved joint");
    assert!(within_a_beat(&f.plan, 30.0));
    let b = s(beat() / f64::from(SR));
    let here = f.plan.joints().into_iter().zip(f.plan.cuts()).find(|(_, c)| *c == (pin.from, pin.to));
    let (out, _) = here.expect("the moved joint is in the new fit");
    assert!((out - pin.out).abs() <= b, "the moved joint sits within a beat of where it was put");
    assert!(pin.from > from, "a bar later leaves the music later");
    // the ghost the editor draws is the same plan
    assert_eq!(rules::fit(&a, s(30.0), Params::default(), &r), Ok(f.clone()));
    // a second, different pin keeps the first
    let j0 = 0;
    let pin2 = rules::landing_pin(&a, &f.plan, j0, f.plan.cuts()[j0].1 + s(2.0)).expect("land later");
    let (f0, t0) = f.plan.cuts()[j0];
    let r2 = rules::with_pin(&r, f0, t0, pin2, SR);
    if let Ok(f2) = fit(&a, 30.0, &r2) {
        assert!(f2.plan.cuts().contains(&(pin.from, pin.to)), "the first moved joint stays");
        assert!(f2.plan.cuts().contains(&(pin2.from, pin2.to)), "the second one too");
    }
}

#[test]
fn choices_differ_and_each_is_valid() {
    let (_, a) = music48();
    for target in [20.0, 30.0, 70.0] {
        let all = rules::choices(&a, s(target), Params::default(), &Rules::default(), 3).expect("choices");
        assert_eq!(all.len(), 3, "{target} s: {} choices", all.len());
        assert_eq!(all[0].fit, fit(&a, target, &Rules::default()).unwrap(), "the first choice is the best fit");
        for (i, c) in all.iter().enumerate() {
            assert!(within_a_beat(&c.fit.plan, target), "{target} s, choice {i}");
            assert!(c.fit.plan.is_playable());
            assert!(c.description.contains("own ending") && c.description.contains("joint"), "{target} s, choice {i}: {}", c.description);
            assert!((0.0..=1.0).contains(&c.score));
            for o in &all[..i] {
                assert_ne!(o.fit.plan, c.fit.plan, "{target} s: two choices are the same");
                // really different: a good part of its music is not in the other, and the line
                // says what plays
                let shared: i64 = c
                    .fit
                    .plan
                    .pieces
                    .iter()
                    .map(|q| o.fit.plan.pieces.iter().map(|p| ((p.src + p.len).min(q.src + q.len) - p.src.max(q.src)).max(0)).sum::<i64>())
                    .sum();
                // (a fit of most of the track has little else to play)
                assert!(
                    target > 40.0 || (shared as f64) < 0.9 * c.fit.plan.len() as f64,
                    "{target} s: choice {i} plays the music of another: {}",
                    c.description
                );
                assert_ne!(o.description, c.description, "{target} s: two choices read the same");
            }
        }
        assert_eq!(all, rules::choices(&a, s(target), Params::default(), &Rules::default(), 3).unwrap(), "deterministic");
    }
}

#[test]
fn half_and_double_tempo_change_the_bar() {
    let (_, a) = music48();
    let bar_len = |a: &Analysis| a.period * music::bar_grid(a).0 as f64;
    let half = music::with_tempo(&a, Tempo::Half).expect("half");
    let double = music::with_tempo(&a, Tempo::Double).expect("double");
    assert!(bar_len(&half) > 1.5 * bar_len(&a), "half the tempo, longer bars");
    assert!(bar_len(&double) < 0.75 * bar_len(&a), "double the tempo, shorter bars");
    assert!(half.bpm < a.bpm && double.bpm > a.bpm);
    for t in [&half, &double] {
        let f = fit(t, 30.0, &Rules::default()).expect("a fit at the fixed tempo");
        assert!(within_a_beat(&f.plan, 30.0) || (secs(f.plan.len()) - 30.0).abs() <= t.period / f64::from(SR));
        for (from, to) in f.plan.cuts() {
            assert!(t.beats.contains(&from) && t.beats.contains(&to), "joints sit on the fixed grid");
        }
    }
}

#[test]
fn a_fade_ending_starts_on_a_downbeat() {
    let (_, a) = music48();
    let bars = music::bars(&a);
    let fade = s(2.0);
    for target in [20.0, 31.0, 60.0] {
        let r = Rules { ending: Ending::Fade(fade), ..Rules::default() };
        let f = fit(&a, target, &r).unwrap_or_else(|e| panic!("{target} s: {e}"));
        assert!(within_a_beat(&f.plan, target), "{target} s");
        assert!(f.end_fade > 0 && f.end_fade < 2 * fade, "{target} s: the fade is {:.2} s", secs(f.end_fade));
        // the source position where the fade starts is a bar start
        let start = f.plan.len() - f.end_fade;
        let mut out = 0;
        let mut src = None;
        for p in &f.plan.pieces {
            if out <= start && start < out + p.len {
                src = Some(p.src + start - out);
            }
            out += p.len;
        }
        let src = src.expect("the fade starts inside the fit");
        assert!(bars.iter().any(|&b| (b - src).abs() <= 2), "{target} s: the fade starts at {:.3} s of the music, not on a downbeat", secs(src));
        if target < 48.0 {
            assert!(f.plan.pieces.last().is_some_and(|p| p.src + p.len < a.len), "{target} s: shorter music fades before its own end");
        }
    }
}

/// Stereo source: a ramp on the left, its negative on the right.
fn ramp(src: i64, len: usize) -> Vec<Vec<f32>> {
    let l: Vec<f32> = (0..len as i64).map(|k| ((src + k) as f32 * 1e-5).sin()).collect();
    let r: Vec<f32> = l.iter().map(|v| -v).collect();
    vec![l, r]
}

#[test]
fn a_fade_per_joint_renders_and_equal_fades_change_nothing() {
    let (_, a) = music48();
    let f = fit(&a, 30.0, &Rules::default()).expect("fit");
    let plan = &f.plan;
    let n = plan.len() as usize;
    let stock = remix::render(plan, 0, n, 2, &mut ramp);
    let k = plan.pieces.len() - 1;
    let same = render_faded(plan, &vec![plan.xfade; k], 0, 0, n, 2, &mut ramp);
    assert_eq!(same, stock, "the plan's own fade at every joint is the stock render");
    // a 0.5 s fade at the first joint only
    let long = s(0.5);
    let mut fades = vec![plan.xfade; k];
    fades[0] = long;
    let soft = render_faded(plan, &fades, 0, 0, n, 2, &mut ramp);
    let j0 = plan.joints()[0];
    let diff = |a: &[f32], b: &[f32], r: std::ops::Range<i64>| r.map(|i| (a[i as usize] - b[i as usize]).abs()).fold(0f32, f32::max);
    assert!(diff(&soft[0], &stock[0], j0 - long / 2..j0 + long / 2) > 1e-3, "the long fade changes the sound around the joint");
    assert_eq!(diff(&soft[0], &stock[0], 0..j0 - long / 2 - 1), 0.0, "and nothing before it");
    if let Some(&j1) = plan.joints().get(1) {
        assert_eq!(diff(&soft[0], &stock[0], j0 + long / 2 + 1..j1 - plan.xfade), 0.0, "nor between it and the next joint");
    }
    // cut into any requests, the same output
    let mut cut: Vec<f32> = Vec::new();
    let mut pos = 0usize;
    let mut step = 7usize;
    while pos < n {
        let m = step.min(n - pos);
        cut.extend(render_faded(plan, &fades, 0, pos as i64, m, 2, &mut ramp)[0].iter());
        pos += m;
        step = step * 7 % 4001 + 1;
    }
    assert_eq!(cut, soft[0]);
    // an end fade quiets the end and leaves the start
    let end = render_faded(plan, &[], s(1.0), 0, n, 2, &mut ramp);
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    assert!(rms(&end[0][n - s(0.2) as usize..]) < 0.5 * rms(&stock[0][n - s(0.2) as usize..]), "the last moments are faded");
    assert_eq!(end[0][..n / 2], stock[0][..n / 2]);
    // fades that do not fit the plan are ignored
    assert_eq!(render_faded(plan, &[s(100.0); 1], 0, 0, n, 2, &mut ramp), stock);
}

#[test]
fn the_next_best_joint_is_another_valid_one() {
    let (_, a) = music48();
    let base = fit(&a, 30.0, &Rules::default()).expect("fit");
    let (pin, f) = rules::next_best(&a, s(30.0), Params::default(), &Rules::default(), &base.plan, 0).expect("a next best");
    assert_ne!((pin.from, pin.to), base.plan.cuts()[0], "a different joint");
    assert!(f.plan.cuts().contains(&(pin.from, pin.to)));
    assert!(within_a_beat(&f.plan, 30.0) && f.plan.is_playable());
    // the match bar around a joint: k = 0 is the joint itself
    let m = rules::match_scores(&a, &base.plan, 0, &Rules::default()).expect("match");
    assert_eq!(m.len(), 33);
    let (from, to) = base.plan.cuts()[0];
    let here = m.iter().find(|x| x.0 == 0).expect("k = 0");
    assert!((here.1 - rules::joint_score(&a, from, to)).abs() < 1e-6 && here.2);
    assert!(m.iter().any(|x| x.1 < here.1), "some moves match worse");
    assert!(rules::match_scores(&a, &base.plan, 99, &Rules::default()).is_err(), "no joint 99");
}

#[test]
fn sections_cover_the_track_and_repeats_share_a_letter() {
    // A A B A B A, four bars each: chords that differ between A and B
    let a_sec = [0, 5, 7, 3];
    let b_sec = [2, 9, 4, 10];
    let roots: Vec<i32> = [a_sec, a_sec, b_sec, a_sec, b_sec, a_sec].concat();
    let x = song(24, &roots, |_| 1.0);
    let a = analyse(&x);
    let secs = music::sections(&a);
    assert!(secs.len() >= 3, "{secs:?}");
    assert_eq!(secs[0].start, 0);
    assert_eq!(secs.last().unwrap().end, a.len);
    for w in secs.windows(2) {
        assert_eq!(w[0].end, w[1].start, "sections meet");
    }
    assert_eq!(secs[0].name, "intro");
    assert_eq!(secs.last().unwrap().name, "end");
    let middle: Vec<&str> = secs[1..secs.len() - 1].iter().map(|s| s.name.as_str()).collect();
    let distinct: std::collections::BTreeSet<&str> = middle.iter().copied().collect();
    assert!(distinct.len() < middle.len() || middle.len() == 1, "repeated material shares a letter: {middle:?}");
    assert_eq!(secs, music::sections(&a), "deterministic");
    // a description names what plays
    let f = fit(&a, 30.0, &Rules::default()).unwrap();
    let d = rules::describe(&a, &secs, &f, Ending::Own);
    assert!(d.starts_with("intro") && d.ends_with("own ending"), "{d}");
}
