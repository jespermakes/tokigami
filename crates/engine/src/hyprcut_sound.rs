//! Hyprcut: Fix the Sound (Jesper Makes fork, 15 Dec 2026; choices first, 17 Dec 2026).
//!
//! Every cut arrives with the camera sound too loud (the saw, the planer) and the voice-over too
//! quiet, and he fixed it clip by clip: about -30 dB on a running machine, +5 dB on the voice from
//! the microphone. `hyprcut.fixSound` measures each audio clip of the open sequence and sets its
//! clip gain, all in one undo step. What it does is his choice, asked first ([`Choices`]): a film
//! where he talks to the camera wants the camera sound as the main sound, not turned down as noise.
//!
//! - **Voice-over** (a sound file on a VO track or from a VO folder, [`crate::hyprcut_bins::role`]):
//!   with `voice`, its loudness is set to [`VO_TARGET`], up or down. His +5 dB on the microphone's
//!   -22.5 LUFS. With `voicePeak`, then all of it as loud as it goes together, until the loudest
//!   peak sits at [`PEAK_MAX`]: as loud as it goes without clipping, still even.
//! - **Camera sound** (the sound of a video clip): with `camera`, only turned down, and only when its
//!   loudest moment is over [`CAMERA_CEILING`]. Quiet clips (footsteps, birds) keep their gain, a
//!   loud one comes down until its loudest moment sits at the ceiling. A gain he set lower stays.
//!   With `talkingHead` it is the main sound instead: levelled like a voice, never cut as noise.
//! - **Music**: with `duck`, its volume dips [`DUCK_DB`] while someone speaks (the voice-over, and
//!   the camera sound in a talking-head film), as volume keyframes. A music clip with volume
//!   keyframes of his own is left alone, and the answer says so.
//! - Sound effects, room tone and unknown sound are left alone.
//!
//! Measuring reads the media, on [`THREADS`] threads: the UI runs [`plan_with`] on a worker thread,
//! shows its [`Progress`] on the fix card and passes the result as `gains` and `ducks`, so the
//! window never waits on a drive. Without `gains` the command measures itself (CLI, agents). The
//! choices are remembered per film (`hyprcut_fix_choices`). One hook: `commands.rs` adds
//! [`commands`] to the list.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};

use filmcraft_audio_dsp::LoudnessMeter;
use filmcraft_project::{ClipId, MediaRef, Project, Sequence, TrackItem};
use filmcraft_render::SourceProvider;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad};
use crate::hyprcut_bins::{Role, role};
use crate::{Result, Session};

/// Voice-over loudness, LUFS integrated over the clip.
pub const VO_TARGET: f64 = -17.5;
/// The loudest moment (400 ms, LUFS) camera sound may have.
pub const CAMERA_CEILING: f64 = -38.0;
/// The highest sample peak `voicePeak` brings the voice to, dBFS: as loud as it goes without clipping.
pub const PEAK_MAX: f64 = -1.0;
/// How far the music dips while someone speaks, dB.
pub const DUCK_DB: f64 = 12.0;
/// The music's fade into and out of a dip, seconds.
const DUCK_FADE_S: f64 = 0.8;
/// How quiet speech may be and still dip the music (the ducking detector's 0 to 10).
const DUCK_SENSITIVITY: f32 = 6.0;
/// Clips shorter than this are not measured (a breath, a click: no loudness to speak of).
const MIN_SECONDS: f64 = 0.4;
/// Gain never goes past these, whatever a measurement says.
const GAIN_RANGE: (f64, f64) = (-60.0, 20.0);
/// Clips measured at once. Each reads its own file, so a film on a drive goes about this much faster.
const THREADS: usize = 4;
/// The key the choices are kept under, per film.
const TOOL: &str = "sound";

/// What Fix the sound does, asked before it runs. Each is one sentence on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    pub voice: bool,
    pub voice_peak: bool,
    pub camera: bool,
    pub talking_head: bool,
    pub duck: bool,
}

impl Default for Choices {
    /// His own levels: the voice-over even, loud camera sound down, the music as he set it.
    fn default() -> Self {
        Choices { voice: true, voice_peak: false, camera: true, talking_head: false, duck: false }
    }
}

/// The choices in the card's order: the key (as `hyprcut.fixSound` takes it) and the sentence.
pub const CHOICES: [(&str, &str); 5] = [
    ("voice", "Bring every voice-over clip to one even level (-17.5 LUFS)"),
    ("voicePeak", "Then make the voice-over as loud as it goes without clipping"),
    ("camera", "Turn loud camera sound down (the saw, the planer); quiet sound stays as it is"),
    ("talkingHead", "Keep the camera sound as the main sound (talking head): level it like a voice, never turn it down as noise"),
    ("duck", "Duck the music under speech (12 dB down while someone talks)"),
];

impl Choices {
    pub fn get(&self, key: &str) -> Option<bool> {
        Some(match key {
            "voice" => self.voice,
            "voicePeak" => self.voice_peak,
            "camera" => self.camera,
            "talkingHead" => self.talking_head,
            "duck" => self.duck,
            _ => return None,
        })
    }

    pub fn set(&mut self, key: &str, on: bool) -> bool {
        let slot = match key {
            "voice" => &mut self.voice,
            "voicePeak" => &mut self.voice_peak,
            "camera" => &mut self.camera,
            "talkingHead" => &mut self.talking_head,
            "duck" => &mut self.duck,
            _ => return false,
        };
        *slot = on;
        true
    }

    /// These choices with the ones `p` names on top; a choice that is not true or false is refused.
    pub fn with(mut self, cmd: &str, p: &Value) -> Result<Choices> {
        for (key, _) in CHOICES {
            match p.get(key) {
                None | Some(Value::Null) => {}
                Some(Value::Bool(b)) => {
                    self.set(key, *b);
                }
                Some(_) => return Err(bad(cmd, format!("`{key}` must be true or false"))),
            }
        }
        Ok(self)
    }

    /// True when the run would change nothing at all.
    pub fn none(&self) -> bool {
        !(self.voice || self.voice_peak || self.camera || self.talking_head || self.duck)
    }
}

/// How many clips of each kind the sequence has (no drive is read).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub voice: usize,
    pub camera: usize,
    pub music: usize,
}

pub fn count(project: &Project, seq: &Sequence) -> Counts {
    let mut c = Counts::default();
    for t in &seq.audio_tracks {
        for it in t.items.iter().filter(|i| i.enabled) {
            match kind_of(project, &t.name, it) {
                Some("voice-over") => c.voice += 1,
                Some("camera") => c.camera += 1,
                _ if is_music(project, &t.name, it) => c.music += 1,
                _ => {}
            }
        }
    }
    c
}

/// What the card offers a film the fix never ran on: his levels, or, with no voice-over at all and
/// camera sound, a talking-head film (the camera sound is what he says).
pub fn suggested(c: Counts) -> Choices {
    if c.voice == 0 && c.camera > 0 { Choices { voice: false, camera: false, talking_head: true, ..Choices::default() } } else { Choices::default() }
}

/// The choices for the open film: the ones it last ran with, or the suggestion; and whether they
/// were remembered.
pub fn choices_for(s: &Session) -> (Choices, bool) {
    if let Some(c) = crate::hyprcut_fix_choices::get(s, TOOL).and_then(|v| serde_json::from_value(v).ok()) {
        return (c, true);
    }
    let counts = s.active_sequence().map(|q| count(&s.project, q)).unwrap_or_default();
    (suggested(counts), false)
}

fn remember(s: &Session, c: Choices) -> Result<()> {
    crate::hyprcut_fix_choices::put(s, TOOL, json!(c)).map_err(|e| bad("hyprcut.fixSound.choices", format!("the choices were not kept: {e}")))
}

/// The steps a run goes through, for the card: [`Progress::step`] holds one.
pub const STEP_FIND: u8 = 0;
pub const STEP_MEASURE: u8 = 1;
pub const STEP_DUCK: u8 = 2;

/// How far a [`plan_with`] has come, for the card. Sound is counted in milliseconds of clip,
/// so a long voice-over weighs what it costs, and the time left comes out right.
#[derive(Default)]
pub struct Progress {
    pub step: AtomicU8,
    pub done_ms: AtomicU64,
    pub total_ms: AtomicU64,
    pub clips_done: AtomicUsize,
    pub clips_total: AtomicUsize,
    pub music_done: AtomicUsize,
    pub music_total: AtomicUsize,
    /// Set it to stop: the measuring ends within a second of sound and nothing is applied.
    pub stop: AtomicBool,
}

impl Progress {
    /// Done, as a fraction of all; None before the clips are counted. Measuring is most of it; the
    /// music, when it is ducked, the last fifth.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total_ms.load(Ordering::Relaxed);
        let measured = (total > 0).then(|| (self.done_ms.load(Ordering::Relaxed) as f64 / total as f64).min(1.0) as f32)?;
        let music = self.music_total.load(Ordering::Relaxed);
        if music == 0 {
            return Some(measured);
        }
        let ducked = self.music_done.load(Ordering::Relaxed) as f32 / music as f32;
        Some(measured * 0.8 + ducked.min(1.0) * 0.2)
    }
}

fn spec(id: &'static str, label: &'static str, params: &'static str, journal: bool, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal, named: crate::commands::NamedKeys::NONE }
}

/// The ids the open window answers (the card): open it, or run it with the card showing.
pub const OPEN: &str = "hyprcut.fixSound.open";
pub const RUN: &str = "hyprcut.fixSound.run";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(
            "hyprcut.fixSound",
            "Fix the Sound",
            r#"{"voice":bool?,"voicePeak":bool?,"camera":bool?,"talkingHead":bool?,"duck":bool?,"gains":[{"clip":id,"gainDb":f64}]?,"ducks":[{"clip":id,"base":f64,"keys":[{"time":ticks,"levelDb":f64}]}]?}  (choices left out: the film's own, see hyprcut.fixSound.choices)"#,
            true,
            fix_sound,
        ),
        spec(
            "hyprcut.fixSound.choices",
            "Fix the Sound: choices",
            r#"{"voice":bool?,"voicePeak":bool?,"camera":bool?,"talkingHead":bool?,"duck":bool?}  (the film's choices; the ones given are changed and kept)"#,
            false,
            choices_cmd,
        ),
        CommandSpec { menu: &["Clip"], ..spec(OPEN, "Fix the Sound…", "{}  (the card with the choices, in the open window)", false, window_only) },
        spec(
            RUN,
            "Fix the Sound: run with the card",
            "{choices as hyprcut.fixSound}  (in the open window, with the card showing the work)",
            false,
            window_only,
        ),
    ]
}

fn window_only(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(OPEN, "the card belongs to the open window; headless, run hyprcut.fixSound"))
}

fn choices_json(c: Choices, remembered: bool, counts: Counts) -> Value {
    json!({
        "choices": c,
        "remembered": remembered,
        "about": CHOICES.iter().map(|(k, say)| json!({"key": k, "on": c.get(k), "says": say})).collect::<Vec<_>>(),
        "clips": {"voiceOver": counts.voice, "camera": counts.camera, "music": counts.music},
    })
}

fn choices_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let (now, remembered) = choices_for(s);
    let next = now.with("hyprcut.fixSound.choices", p)?;
    let changed = next != now;
    if changed {
        remember(s, next)?;
    }
    let counts = s.active_sequence().map(|q| count(&s.project, q)).unwrap_or_default();
    Ok(choices_json(next, remembered || changed, counts))
}

/// What happens to one clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub clip: ClipId,
    /// `voice-over` or `camera`.
    pub kind: &'static str,
    /// The clip's loudness without its gain: integrated for voice-over, loudest moment for camera.
    pub measured: f64,
    /// Its highest sample peak without its gain, dBFS.
    pub peak: f64,
    pub before: f64,
    pub after: f64,
}

/// One music clip's dips: its level and the keyframes (timeline time, dB).
#[derive(Clone, Debug, PartialEq)]
pub struct Duck {
    pub clip: ClipId,
    pub base: f64,
    pub keys: Vec<(Tick, f64)>,
    /// The clip and the sound under it as they were measured ([`crate::hyprcut_duck::stamp`]);
    /// the dips are refused for a clip that changed since (RE-14). None: not checked.
    pub stamp: Option<u64>,
}

/// What a run found to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub fixes: Vec<Fix>,
    pub ducks: Vec<Duck>,
    /// Music clips under speech left alone: they have volume keyframes of his own.
    pub music_kept: usize,
    /// Clips it would have measured that sit on a locked track: left as they are (AG-05).
    pub locked: usize,
}

/// What a plan changes, counted for the card's last line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub voice: usize,
    pub camera_down: usize,
    pub camera_levelled: usize,
    pub camera_kept: usize,
    pub ducked: usize,
    pub music_kept: usize,
    /// Clips on locked tracks, left as they were.
    pub locked: usize,
}

impl Plan {
    pub fn outcome(&self, c: Choices) -> Outcome {
        let moved = |f: &&Fix| (f.after - f.before).abs() >= 0.05;
        let camera = || self.fixes.iter().filter(|f| f.kind == "camera");
        let camera_moved = camera().filter(moved).count();
        Outcome {
            voice: self.fixes.iter().filter(|f| f.kind == "voice-over").filter(moved).count(),
            camera_down: if c.talking_head { 0 } else { camera_moved },
            camera_levelled: if c.talking_head { camera_moved } else { 0 },
            camera_kept: camera().count() - camera_moved,
            ducked: self.ducks.len(),
            music_kept: self.music_kept,
            locked: self.locked,
        }
    }
}

/// What kind of sound a clip is, for this command: voice-over, camera sound, or left alone.
pub(crate) fn kind_of(project: &Project, track: &str, it: &TrackItem) -> Option<&'static str> {
    let m = project.item(it.item).and_then(|i| i.as_media())?;
    let MediaRef::File { path } = &m.media else { return None };
    // a clip on a VO track is voice-over whatever the file is (roughcut puts HAL's lines there as video)
    if role(filmcraft_media::MediaKind::AudioOnly, "", &[track]) == Role::VoiceOver {
        return Some("voice-over");
    }
    match role(m.info.kind, path, &[track]) {
        Role::VoiceOver => Some("voice-over"),
        Role::Footage => Some("camera"),
        _ => None,
    }
}

fn is_music(project: &Project, track: &str, it: &TrackItem) -> bool {
    let Some(m) = project.item(it.item).and_then(|i| i.as_media()) else { return false };
    let MediaRef::File { path } = &m.media else { return false };
    role(m.info.kind, path, &[track]) == Role::Music
}

/// Integrated loudness, loudest moment and sample peak (dBFS) of a clip's signal as it plays (with
/// its gain).
fn loudness(item: &TrackItem, sr: u32, sources: &dyn SourceProvider, progress: &Progress) -> Option<(f64, f64, f64)> {
    let a0 = item.start.to_units_floor(sr as i64);
    let a1 = item.end().to_units_floor(sr as i64);
    let mono = filmcraft_render::audio::clip_is_mono(item, sources)?;
    let mut meter = LoudnessMeter::new(sr as f64, if mono { 1 } else { 2 });
    let mut peak = 0.0f32;
    let mut pos = a0;
    while pos < a1 {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = (a1 - pos).min(sr as i64) as usize;
        let [l, r] = filmcraft_render::audio::clip_signal(item, pos, n, sr, sources)?;
        peak = l.iter().chain(&r).fold(peak, |m, x| m.max(x.abs()));
        if mono {
            let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
            meter.process(&[&m]);
        } else {
            meter.process(&[&l, &r]);
        }
        pos += n as i64;
        progress.done_ms.fetch_add(n as u64 * 1000 / u64::from(sr.max(1)), Ordering::Relaxed);
    }
    let (i, m) = (meter.integrated(), meter.max_momentary());
    let peak = 20.0 * f64::from(peak.max(1e-9)).log10();
    (i.is_finite() && m.is_finite() && i > -70.0).then_some((i, m, peak))
}

/// The gain a clip should get, from its kind, its loudness without gain, its gain now and the choices.
pub fn new_gain(kind: &str, integrated: f64, loudest: f64, gain: f64, c: Choices) -> f64 {
    let g = match kind {
        "voice-over" if c.voice => VO_TARGET - integrated,
        "camera" if c.talking_head => VO_TARGET - integrated,
        "camera" if c.camera => gain.min(CAMERA_CEILING - loudest),
        _ => gain,
    };
    g.clamp(GAIN_RANGE.0, GAIN_RANGE.1)
}

/// With `voicePeak`: the voice clips all move by the same amount, until the loudest peak among them
/// sits at [`PEAK_MAX`]. Up when there is room, down when the levelled voice would clip.
pub fn peak_up(fixes: &mut [Fix], c: Choices) {
    if !c.voice_peak {
        return;
    }
    let speech = |f: &Fix| f.kind == "voice-over" || (c.talking_head && f.kind == "camera");
    let Some(room) = fixes.iter().filter(|f| speech(f)).map(|f| PEAK_MAX - (f.peak + f.after)).reduce(f64::min) else { return };
    for f in fixes.iter_mut().filter(|f| speech(f)) {
        f.after = ((f.after + room).clamp(GAIN_RANGE.0, GAIN_RANGE.1) * 10.0).round() / 10.0;
    }
}

/// Measure every voice-over and camera clip of `seq` with his own levels (reads the media; run it
/// off the UI thread).
pub fn plan(project: &Project, seq: &Sequence, sources: &dyn SourceProvider) -> Vec<Fix> {
    plan_with(project, seq, sources, &Progress::default(), Choices::default()).map(|p| p.fixes).unwrap_or_default()
}

/// What `c` asks for on `seq`, counting into `progress`; None when it was stopped. The fixes come
/// in track order.
pub fn plan_with(project: &Project, seq: &Sequence, sources: &dyn SourceProvider, progress: &Progress, c: Choices) -> Option<Plan> {
    progress.step.store(STEP_FIND, Ordering::Relaxed);
    let sr = seq.settings.sample_rate.max(1);
    let wanted = |kind: &str| match kind {
        "voice-over" => c.voice || c.voice_peak,
        _ => c.camera || c.talking_head,
    };
    // a locked track is his: never measured, never changed, counted so the card can say so
    let all: Vec<(bool, &'static str, &TrackItem)> = seq
        .audio_tracks
        .iter()
        .flat_map(|t| t.items.iter().filter(|i| i.enabled).filter_map(move |it| Some((t.locked, kind_of(project, &t.name, it)?, it))))
        .filter(|(_, kind, it)| wanted(kind) && it.duration.seconds() >= MIN_SECONDS)
        .collect();
    let mut locked = all.iter().filter(|(l, _, _)| *l).count();
    let todo: Vec<(&'static str, &TrackItem)> = all.into_iter().filter(|(l, _, _)| !l).map(|(_, k, it)| (k, it)).collect();
    let music: Vec<&TrackItem> = if c.duck {
        let beds: Vec<(bool, &TrackItem)> = seq
            .audio_tracks
            .iter()
            .flat_map(|t| t.items.iter().filter(|i| i.enabled).filter(move |it| is_music(project, &t.name, it)).map(move |it| (t.locked, it)))
            .collect();
        locked += beds.iter().filter(|(l, _)| *l).count();
        beds.into_iter().filter(|(l, _)| !l).map(|(_, it)| it).collect()
    } else {
        Vec::new()
    };
    progress.clips_total.store(todo.len(), Ordering::Relaxed);
    progress.music_total.store(music.len(), Ordering::Relaxed);
    progress.total_ms.store(todo.iter().map(|(_, it)| (it.duration.seconds() * 1000.0) as u64).sum::<u64>().max(1), Ordering::Relaxed);
    progress.step.store(STEP_MEASURE, Ordering::Relaxed);
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, Fix)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS.min(todo.len()).max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    while !progress.stop.load(Ordering::Relaxed) {
                        let n = next.fetch_add(1, Ordering::Relaxed);
                        let Some((kind, it)) = todo.get(n) else { break };
                        if let Some((i, m, pk)) = loudness(it, sr, sources, progress) {
                            // the clip gain applies after the effects, linearly: take it off to get the clip itself
                            let (i, m, pk) = (i - it.gain_db, m - it.gain_db, pk - it.gain_db);
                            let after = (new_gain(kind, i, m, it.gain_db, c) * 10.0).round() / 10.0;
                            let main = *kind == "voice-over" || c.talking_head;
                            mine.push((n, Fix { clip: it.id, kind, measured: if main { i } else { m }, peak: pk, before: it.gain_db, after }));
                        }
                        progress.clips_done.fetch_add(1, Ordering::Relaxed);
                    }
                    mine
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    if progress.stop.load(Ordering::Relaxed) {
        return None;
    }
    out.sort_by_key(|(n, _)| *n);
    let mut fixes: Vec<Fix> = out.into_iter().map(|(_, f)| f).collect();
    peak_up(&mut fixes, c);
    progress.done_ms.store(progress.total_ms.load(Ordering::Relaxed), Ordering::Relaxed);

    progress.step.store(STEP_DUCK, Ordering::Relaxed);
    let (ducks, music_kept) = duck_plan(project, seq, &music, sources, progress, c)?;
    Some(Plan { fixes, ducks, music_kept, locked })
}

/// The music's dips under speech; None when stopped.
fn duck_plan(
    project: &Project,
    seq: &Sequence,
    music: &[&TrackItem],
    sources: &dyn SourceProvider,
    progress: &Progress,
    c: Choices,
) -> Option<(Vec<Duck>, usize)> {
    let sr = seq.settings.sample_rate.max(1);
    let speech: Vec<&TrackItem> = seq
        .audio_tracks
        .iter()
        .flat_map(|t| {
            t.items.iter().filter(|i| i.enabled).filter(move |it| match kind_of(project, &t.name, it) {
                Some("voice-over") => true,
                Some("camera") => c.talking_head,
                _ => false,
            })
        })
        .collect();
    let mut ducks = Vec::new();
    let mut kept = 0;
    for it in music {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let triggers: Vec<&TrackItem> = speech.iter().copied().filter(|o| o.range().overlaps(&it.range())).collect();
        let level = it.effect("volume").and_then(|e| e.param("level"));
        if !triggers.is_empty() && level.is_some_and(|p| p.is_animated()) {
            kept += 1; // his own volume keyframes: his ride on the music stays
        } else if !triggers.is_empty() {
            let base = level.and_then(|p| p.value.as_f64()).unwrap_or(0.0);
            let (a0, a1) = (it.start.to_units_floor(sr as i64), it.end().to_units_floor(sr as i64));
            let env = crate::essential_sound::trigger_envelope(&triggers, a0, a1, sr, sources);
            let thr = filmcraft_audio_dsp::ducking::sensitivity_threshold_db(DUCK_SENSITIVITY);
            let regions = filmcraft_audio_dsp::ducking::activity(&env, 0.01, thr, 0.1, 0.25);
            let (start_s, end_s) = (a0 as f64 / f64::from(sr), a1 as f64 / f64::from(sr));
            let abs: Vec<(f64, f64)> = regions.iter().map(|(x, y)| (start_s + x, start_s + y)).collect();
            let keys = filmcraft_audio_dsp::ducking::duck_keyframes(&abs, start_s, end_s, base, -DUCK_DB, DUCK_FADE_S);
            if !keys.is_empty() {
                let keys = keys.iter().map(|(t, v)| (Tick::from_seconds_f64(*t).clamp(it.start, it.end()), *v)).collect();
                ducks.push(Duck { clip: it.id, base, keys, stamp: crate::hyprcut_duck::stamp(seq, it.id) });
            }
        }
        progress.music_done.fetch_add(1, Ordering::Relaxed);
    }
    Some((ducks, kept))
}

pub(crate) fn parse_ducks(cmd: &str, list: &[Value]) -> Result<Vec<Duck>> {
    list.iter()
        .map(|d| {
            let clip = d.get("clip").and_then(Value::as_u64).ok_or_else(|| bad(cmd, "each of `ducks` needs `clip`"))?;
            let base = d.get("base").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0);
            let keys = d
                .get("keys")
                .and_then(Value::as_array)
                .ok_or_else(|| bad(cmd, "each of `ducks` needs `keys`"))?
                .iter()
                .map(|k| match (k.get("time").and_then(Value::as_i64), k.get("levelDb").and_then(Value::as_f64)) {
                    (Some(t), Some(db)) if db.is_finite() => Ok((Tick(t), db.clamp(-96.0, 15.0))),
                    _ => Err(bad(cmd, "each key needs `time` (ticks) and a finite `levelDb`")),
                })
                .collect::<Result<_>>()?;
            Ok(Duck { clip: ClipId(clip), base, keys, stamp: d.get("stamp").and_then(Value::as_u64) })
        })
        .collect()
}

fn fix_sound(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "hyprcut.fixSound";
    let (film, _) = choices_for(s);
    let c = film.with(cmd, p)?;
    let (gains, ducks, music_kept, planned_locked): (Vec<(ClipId, f64)>, Vec<Duck>, usize, usize) = match p.get("gains").and_then(Value::as_array) {
        Some(list) => {
            let gains = list
                .iter()
                .map(|g| match (g.get("clip").and_then(Value::as_u64), g.get("gainDb").and_then(Value::as_f64)) {
                    (Some(c), Some(db)) if db.is_finite() => Ok((ClipId(c), db.clamp(GAIN_RANGE.0, GAIN_RANGE.1))),
                    _ => Err(bad(cmd, "each of `gains` needs `clip` and a finite `gainDb`")),
                })
                .collect::<Result<_>>()?;
            let ducks = parse_ducks(cmd, p.get("ducks").and_then(Value::as_array).map_or(&[][..], Vec::as_slice))?;
            (gains, ducks, 0, 0)
        }
        None => {
            let seq = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
            let provider = s.media.provider(s.project.clone(), s.services.clone());
            let plan = plan_with(&s.project, seq, &provider, &Progress::default(), c).unwrap_or_default();
            (plan.fixes.into_iter().map(|f| (f.clip, f.after)).collect(), plan.ducks, plan.music_kept, plan.locked)
        }
    };
    if c != film || crate::hyprcut_fix_choices::get(s, TOOL).is_none() {
        // what it ran with is what the film offers next time; a choice not kept must not stop the fix
        if let Err(e) = remember(s, c) {
            log::warn!("hyprcut: {e}");
        }
    }
    // a clip on a locked track keeps what it has, whatever the gains name (AG-05)
    let (changed, ducks, locked) = {
        let seq = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
        let on_locked = |c: ClipId| seq.audio_tracks.iter().any(|t| t.locked && t.items.iter().any(|i| i.id == c));
        let mut locked: Vec<u64> = Vec::new();
        let mut keep = |c: ClipId| {
            if on_locked(c) {
                if !locked.contains(&c.0) {
                    locked.push(c.0);
                }
                false
            } else {
                true
            }
        };
        let changed: Vec<(ClipId, f64)> =
            gains.into_iter().filter(|(c, g)| seq.find_item(*c).is_some_and(|(_, i)| (i.gain_db - g).abs() >= 0.05)).filter(|(c, _)| keep(*c)).collect();
        let ducks: Vec<Duck> = ducks.into_iter().filter(|d| keep(d.clip)).collect();
        (changed, ducks, locked.len() + planned_locked)
    };
    // dips measured on a clip that changed since are refused, not laid over his edit (RE-14)
    let (ducks, stale) = crate::hyprcut_duck::fresh(s.active_sequence().ok_or(crate::EngineError::NoSequence)?, ducks);
    if changed.is_empty() && ducks.is_empty() {
        return Ok(json!({"changed": 0, "clips": [], "ducked": 0, "musicKept": music_kept, "lockedSkipped": locked, "stale": stale, "choices": c}));
    }
    let (applied, ducked) = s.edit_sequence("Fix the Sound", move |q, _, _| {
        let mut applied = Vec::new();
        let mut ducked = Vec::new();
        for i in q.audio_tracks.iter_mut().filter(|t| !t.locked).flat_map(|t| t.items.iter_mut()) {
            if let Some((_, g)) = changed.iter().find(|(c, _)| *c == i.id) {
                applied.push(json!({"clip": i.id.0, "before": i.gain_db, "gainDb": g}));
                i.gain_db = *g;
            }
            if let Some(d) = ducks.iter().find(|d| d.clip == i.id)
                && crate::hyprcut_duck::put(i, d)
            {
                ducked.push(i.id.0);
            }
        }
        Ok((applied, ducked))
    })?;
    Ok(
        json!({"changed": applied.len(), "clips": applied, "ducked": ducked.len(), "duckedClips": ducked, "musicKept": music_kept, "lockedSkipped": locked, "stale": stale, "choices": c}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIS: Choices = Choices { voice: true, voice_peak: false, camera: true, talking_head: false, duck: false };

    #[test]
    fn voice_over_meets_the_target_from_either_side() {
        assert!(new_gain("voice-over", -22.5, -18.0, 0.0, HIS) > 0.0, "a quiet take comes up");
        assert!(new_gain("voice-over", -12.0, -8.0, 0.0, HIS) < 0.0, "a hot take comes down");
        let off = Choices { voice: false, ..HIS };
        assert!((new_gain("voice-over", -22.5, -18.0, 3.0, off) - 3.0).abs() < 1e-9, "with voice off its gain stays");
    }

    #[test]
    fn camera_sound_only_comes_down_and_only_when_loud() {
        let quiet = new_gain("camera", -50.0, -45.0, -8.0, HIS);
        assert!((quiet - -8.0).abs() < 1e-9, "footsteps keep the gain they have, not raised");
        let saw = new_gain("camera", -12.0, -6.0, -8.0, HIS);
        assert!(saw < -8.0, "the saw comes down");
        assert!(new_gain("camera", -12.0, -6.0, -50.0, HIS) <= -50.0, "a gain he set lower stays");
    }

    #[test]
    fn in_a_talking_head_film_the_camera_sound_is_levelled_like_a_voice_not_cut_as_noise() {
        let head = Choices { talking_head: true, ..HIS };
        let quiet_speech = new_gain("camera", -26.0, -20.0, 0.0, head);
        assert!(quiet_speech > 0.0, "quiet speech to camera comes up");
        let loud_speech = new_gain("camera", -20.0, -14.0, 0.0, head);
        assert!(loud_speech > new_gain("camera", -20.0, -14.0, 0.0, HIS), "it is not cut down to the machine ceiling");
    }

    #[test]
    fn as_loud_as_it_goes_keeps_the_voice_even_and_the_loudest_peak_under_clipping() {
        let fix = |clip, peak, after| Fix { clip: ClipId(clip), kind: "voice-over", measured: -20.0, peak, before: 0.0, after };
        let mut fixes = vec![fix(1, -12.0, 2.5), fix(2, -9.0, 2.5), Fix { kind: "camera", ..fix(3, -3.0, -10.0) }];
        let before = fixes.clone();
        peak_up(&mut fixes, Choices { voice_peak: true, ..HIS });
        let top = fixes.iter().filter(|f| f.kind == "voice-over").map(|f| f.peak + f.after).fold(f64::MIN, f64::max);
        assert!(top <= PEAK_MAX + 0.05 && top > PEAK_MAX - 0.2, "the loudest voice peak sits just under clipping: {top}");
        assert!(fixes[0].after > before[0].after, "the voice came up");
        assert!((fixes[0].after - fixes[1].after).abs() < 1e-9, "and stayed even");
        assert_eq!(fixes[2], before[2], "camera sound is not voice");
        let mut again = before.clone();
        peak_up(&mut again, HIS);
        assert_eq!(again, before, "off, nothing moves");
    }

    #[test]
    fn a_film_without_voice_over_is_offered_as_a_talking_head() {
        assert!(suggested(Counts { voice: 0, camera: 12, music: 1 }).talking_head);
        let vo = suggested(Counts { voice: 3, camera: 12, music: 1 });
        assert!(!vo.talking_head && vo.voice && vo.camera, "with voice-over, his own levels");
    }

    #[test]
    fn a_choice_that_is_not_yes_or_no_is_refused() {
        assert!(HIS.with("x", &json!({"duck": "yes"})).is_err());
        let c = HIS.with("x", &json!({"duck": true, "camera": false})).unwrap();
        assert!(c.duck && !c.camera && c.voice, "only the named ones change");
    }

    /// AG-05: a locked track is his: Fix Sound leaves its clips as they are and says so.
    #[test]
    fn a_locked_music_bed_is_untouched_and_the_answer_says_so() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let it = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| t.items.iter()).next().cloned().expect("the demo film has sound");
        let seq = s.state.active_sequence.unwrap();
        let p = std::sync::Arc::make_mut(&mut s.project);
        let q = p.sequence_mut(seq).unwrap();
        q.audio_tracks.iter_mut().find(|t| t.items.iter().any(|i| i.id == it.id)).unwrap().locked = true;
        let before = s.active_sequence().unwrap().find_item(it.id).unwrap().1.clone();
        let second = it.start.0 + Tick::from_seconds_f64(1.0).0;
        let r = s
            .execute(
                "hyprcut.fixSound",
                json!({"gains": [{"clip": it.id.0, "gainDb": before.gain_db - 6.0}],
                       "ducks": [{"clip": it.id.0, "base": 0.0, "keys": [{"time": it.start.0, "levelDb": 0.0}, {"time": second, "levelDb": -12.0}]}]}),
            )
            .unwrap();
        assert_eq!(&s.active_sequence().unwrap().find_item(it.id).unwrap().1.clone(), &before, "the locked clip is as it was");
        assert_eq!(r["ducked"], 0);
        assert_eq!(r["changed"], 0);
        assert!(r["lockedSkipped"].as_u64().is_some_and(|n| n >= 1), "the answer says a locked clip was left: {r}");
    }

    #[test]
    fn the_levels_and_the_music_dips_are_one_undo_step() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let it = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| t.items.iter()).next().cloned().expect("the demo film has sound");
        let level = |s: &Session| {
            let (_, i) = s.active_sequence().unwrap().find_item(it.id).unwrap();
            (i.gain_db, i.effect("volume").and_then(|e| e.param("level")).is_some_and(|p| p.is_animated()))
        };
        let before = level(&s);
        let second = it.start.0 + Tick::from_seconds_f64(1.0).0;
        let r = s
            .execute(
                "hyprcut.fixSound",
                json!({"gains": [{"clip": it.id.0, "gainDb": before.0 - 6.0}],
                       "ducks": [{"clip": it.id.0, "base": 0.0, "keys": [{"time": it.start.0, "levelDb": 0.0}, {"time": second, "levelDb": -12.0}]}]}),
            )
            .unwrap();
        assert_eq!(r["ducked"], 1);
        let after = level(&s);
        assert!(after.0 < before.0 && after.1, "gain down and the music dips");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(level(&s), before, "one undo takes both back");
    }
}
