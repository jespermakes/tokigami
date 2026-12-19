//! Fit music's settings on a clip (Jesper Makes fork, wave 2, 16 Dec 2026): what the editor
//! marked (keep, skip, hit points, moved joints), how the music ends, the tempo fix, the chosen
//! choice and each joint's fade. A later fit keeps them unless a call changes them.
//!
//! **Where they live.** As JSON text in the parameter `hyprcut.fit` of the clip's hidden remix
//! effect instance, beside the stock plan (`filmcraft_render::hyprcut_fit`), with the fades the
//! render needs in `hyprcut.fades` and `hyprcut.endFade`. That is the least intrusive place: no
//! project format or upstream struct changes, old files open unchanged, and the settings share
//! the plan's life. Undo, save, reopen, copy and paste carry them with the plan; Revert drops
//! them with it; a stock re-plan (Remix Properties) rebuilds the instance without them, which is
//! right because its joints are new.
//!
//! Units: `keep`, `skip`, `hits[].source`, `pinned[].from/to` and `fades[].from/to` are seconds
//! in the music file; `hits[].film` is sequence time; `pinned[].at` is seconds from the clip's
//! start (so a moved clip keeps its joints); `fade` (the end) and `fades[].fade` are seconds.
//!
//! Also here: the analysis lookups that never read the drive ([`cached`]), the tempo-fixed
//! analysis and the choices, each cached so the editor's queries while dragging stay fast.

use std::sync::{Arc, Mutex, OnceLock, Weak};

use filmcraft_audio_dsp::hyprcut_fit_music::{self as music, Section, Tempo};
use filmcraft_audio_dsp::hyprcut_fit_rules::{self as rules, Choice, Ending, Fit, Hit, Pin, Rules};
use filmcraft_audio_dsp::remix::{self as dsp, Analysis, Params};
use filmcraft_project::{ClipId, ItemId, TrackItem};
use filmcraft_render::remix::{Remix, TickPiece};
use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

/// A hit point: the music moment `source` (seconds in the file) plays at `film` (sequence time).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitMark {
    pub source: f64,
    pub film: f64,
}

/// A joint the editor moved: leaves the file at `from`, continues at `to`, `at` seconds into the clip.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinMark {
    pub from: f64,
    pub to: f64,
    pub at: f64,
}

/// The fade of the joint that leaves the file at `from` and continues at `to`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointFade {
    pub from: f64,
    pub to: f64,
    pub fade: f64,
}

/// The fit settings of a clip (see the module documentation).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub keep: Vec<[f64; 2]>,
    pub skip: Vec<[f64; 2]>,
    pub hits: Vec<HitMark>,
    /// `own` or `fade`.
    pub ending: String,
    /// The end's fade-out (seconds), for `ending: fade`.
    pub fade: f64,
    /// `half`, `normal` or `double`.
    pub tempo: String,
    /// Which of the choices plays (0 = the best fit).
    pub choice: usize,
    pub pinned: Vec<PinMark>,
    pub fades: Vec<JointFade>,
}

/// The end's fade when none is given (seconds).
pub const DEFAULT_END_FADE: f64 = 2.0;
/// The longest fade at a joint or at the end (seconds).
pub const MAX_FADE_SECONDS: f64 = 8.0;
/// How close two file positions must be to name the same joint (seconds).
pub const SAME_POINT: f64 = 0.002;
/// How many choices the editor is offered.
pub const CHOICES: usize = 3;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            keep: Vec::new(),
            skip: Vec::new(),
            hits: Vec::new(),
            ending: "own".into(),
            fade: DEFAULT_END_FADE,
            tempo: "normal".into(),
            choice: 0,
            pinned: Vec::new(),
            fades: Vec::new(),
        }
    }
}

impl Settings {
    /// The settings stored on `it` (the defaults when it has none, or they are damaged).
    pub fn of(it: &TrackItem) -> Settings {
        filmcraft_render::hyprcut_fit::settings(it).and_then(|s| serde_json::from_str::<Settings>(&s).ok()).map(Settings::sane).unwrap_or_default()
    }

    /// Damaged values dropped or put back in range (a hand-edited or hostile file).
    fn sane(mut self) -> Settings {
        let ok = |x: f64| x.is_finite();
        self.keep.retain(|r| ok(r[0]) && ok(r[1]) && r[1] > r[0]);
        self.skip.retain(|r| ok(r[0]) && ok(r[1]) && r[1] > r[0]);
        self.hits.retain(|h| ok(h.source) && ok(h.film));
        self.pinned.retain(|p| ok(p.from) && ok(p.to) && ok(p.at));
        self.fades.retain(|f| ok(f.from) && ok(f.to) && ok(f.fade) && f.fade >= 0.0);
        for v in [self.keep.len(), self.skip.len(), self.hits.len(), self.pinned.len()] {
            if v > rules::MAX_MARKS {
                return Settings::default();
            }
        }
        self.fades.truncate(dsp::MAX_PIECES);
        if !["own", "fade"].contains(&self.ending.as_str()) {
            self.ending = "own".into();
        }
        if Tempo::parse(&self.tempo).is_none() {
            self.tempo = "normal".into();
        }
        if !ok(self.fade) || self.fade <= 0.0 {
            self.fade = DEFAULT_END_FADE;
        }
        self.fade = self.fade.min(MAX_FADE_SECONDS);
        self
    }

    pub fn tempo(&self) -> Tempo {
        Tempo::parse(&self.tempo).unwrap_or_default()
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// These settings with what a `hyprcut.music.fit` call changes (`keep`, `skip`, `hits`,
    /// `ending`, `fade`, `tempo`, `choice`, and `pinned: []` to let go of moved joints). Refuses
    /// malformed values with a plain reason. A tempo change lets go of the moved joints (they
    /// were placed on the old beats).
    pub fn merged(&self, p: &Value) -> std::result::Result<Settings, String> {
        let mut s = self.clone();
        let ranges = |k: &str| -> std::result::Result<Option<Vec<[f64; 2]>>, String> {
            let Some(v) = p.get(k) else { return Ok(None) };
            let bad = || format!("`{k}` is a list of [start, end] pairs in seconds of the music, start before end");
            let list = v.as_array().ok_or_else(bad)?;
            if list.len() > rules::MAX_MARKS {
                return Err(format!("at most {} `{k}` stretches", rules::MAX_MARKS));
            }
            list.iter()
                .map(|r| match r.as_array().map(|a| (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64), a.len())) {
                    Some((Some(x), Some(y), 2)) if x.is_finite() && y.is_finite() && y > x && x >= 0.0 => Ok([x, y]),
                    _ => Err(bad()),
                })
                .collect::<std::result::Result<Vec<_>, String>>()
                .map(Some)
        };
        if let Some(k) = ranges("keep")? {
            s.keep = k;
        }
        if let Some(k) = ranges("skip")? {
            s.skip = k;
        }
        if let Some(v) = p.get("hits") {
            let bad = || "`hits` is a list of {\"source\": seconds in the music, \"film\": sequence time}".to_string();
            let list = v.as_array().ok_or_else(bad)?;
            if list.len() > rules::MAX_MARKS {
                return Err(format!("at most {} hit points", rules::MAX_MARKS));
            }
            s.hits = list
                .iter()
                .map(|h| match (h.get("source").and_then(Value::as_f64), h.get("film").and_then(Value::as_f64)) {
                    (Some(source), Some(film)) if source.is_finite() && film.is_finite() && source >= 0.0 && film >= 0.0 => Ok(HitMark { source, film }),
                    _ => Err(bad()),
                })
                .collect::<std::result::Result<_, _>>()?;
        }
        if let Some(v) = p.get("ending") {
            match v.as_str() {
                Some(e @ ("own" | "fade")) => s.ending = e.into(),
                _ => return Err("`ending` is \"own\" or \"fade\"".into()),
            }
        }
        if let Some(v) = p.get("fade") {
            match v.as_f64() {
                Some(f) if f.is_finite() && f > 0.0 && f <= MAX_FADE_SECONDS => s.fade = f,
                _ => return Err(format!("`fade` is the end's fade in seconds, more than 0 and at most {MAX_FADE_SECONDS}")),
            }
        }
        if let Some(v) = p.get("tempo") {
            let t = v.as_str().and_then(Tempo::parse).ok_or("`tempo` is \"half\", \"normal\" or \"double\"")?;
            if t.id() != s.tempo {
                s.pinned.clear();
            }
            s.tempo = t.id().into();
        }
        if let Some(v) = p.get("choice") {
            s.choice = v.as_u64().filter(|c| *c < 1000).ok_or("`choice` is a number: 0 is the best fit")? as usize;
        }
        if let Some(v) = p.get("pinned") {
            if v.as_array().is_some_and(Vec::is_empty) {
                s.pinned.clear();
            } else {
                return Err("`pinned` can only be set to [] (let go of the moved joints): move joints with hyprcut.music.fit.joint".into());
            }
        }
        Ok(s)
    }
}

// ------------------------------------------------------------------------------------- frame

/// How one fitted clip maps the analysis (samples from the clip's source In) to the file and the film.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub item: ItemId,
    pub source_in: Tick,
    /// Where the clip starts in the sequence.
    pub start: Tick,
    /// The music the analysis covers (the clip's length before any fit).
    pub original: Tick,
    pub sr: u32,
}

impl Frame {
    pub fn of(s: &Session, c: ClipId) -> std::result::Result<(Frame, TrackItem), String> {
        let seq = s.active_sequence().ok_or("no sequence is open")?;
        let (_, it) = seq.find_item(c).ok_or("that clip is not in the open sequence")?;
        let original = Remix::of(it).map_or(it.duration, |r| r.original);
        let f = Frame { item: it.item, source_in: it.source_in, start: it.start, original, sr: seq.settings.sample_rate.max(1) };
        Ok((f, it.clone()))
    }
    fn r(&self) -> i64 {
        i64::from(self.sr)
    }
    /// Analysis samples of a file position (seconds).
    pub fn src(&self, secs: f64) -> i64 {
        (Tick::from_seconds_f64(secs) - self.source_in).to_units_floor(self.r())
    }
    /// File seconds of an analysis position.
    pub fn src_secs(&self, x: i64) -> f64 {
        (self.source_in + Tick::from_units(x, self.r())).seconds()
    }
    /// Output samples (from the clip's start) of a sequence time (seconds).
    pub fn out(&self, film: f64) -> i64 {
        (Tick::from_seconds_f64(film) - self.start).to_units_floor(self.r())
    }
    /// Sequence seconds of an output position.
    pub fn film_secs(&self, x: i64) -> f64 {
        (self.start + Tick::from_units(x, self.r())).seconds()
    }
    pub fn secs(&self, x: i64) -> f64 {
        Tick::from_units(x, self.r()).seconds()
    }
    pub fn samples(&self, secs: f64) -> i64 {
        Tick::from_seconds_f64(secs).to_units_floor(self.r())
    }

    /// The planner's marks for `s`.
    pub fn rules(&self, s: &Settings) -> Rules {
        Rules {
            keep: s.keep.iter().map(|r| (self.src(r[0]), self.src(r[1]))).collect(),
            skip: s.skip.iter().map(|r| (self.src(r[0]), self.src(r[1]))).collect(),
            hits: s.hits.iter().map(|h| Hit { src: self.src(h.source), out: self.out(h.film) }).collect(),
            pins: s.pinned.iter().map(|p| Pin { from: self.src(p.from), to: self.src(p.to), out: self.samples(p.at) }).collect(),
            ending: if s.ending == "fade" { Ending::Fade(self.samples(s.fade)) } else { Ending::Own },
        }
    }

    /// A clip's stored plan in analysis samples.
    pub fn plan(&self, rm: &Remix) -> dsp::Plan {
        let mut p = rm.plan_at(self.sr);
        let m0 = self.source_in.to_units_floor(self.r());
        for piece in &mut p.pieces {
            piece.src -= m0;
        }
        p
    }

    /// A pin as the settings store it.
    pub fn pin_mark(&self, p: Pin) -> PinMark {
        PinMark { from: self.src_secs(p.from), to: self.src_secs(p.to), at: self.secs(p.out) }
    }

    /// The pieces of a plan as the editor sees them: file position, length, sequence time (seconds).
    pub fn pieces_json(&self, plan: &dsp::Plan) -> Value {
        let mut out = 0i64;
        Value::Array(
            plan.pieces
                .iter()
                .map(|p| {
                    let v = json!({"source": self.src_secs(p.src), "len": self.secs(p.len), "film": self.film_secs(out)});
                    out += p.len;
                    v
                })
                .collect(),
        )
    }
}

/// Whether two file positions (seconds) name the same point of a joint.
pub fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_POINT
}

// ------------------------------------------------------------------------------------- analysis

/// The clip's analysis if a worker (or an earlier fit) has made it: never reads the drive.
pub fn cached(f: &Frame) -> Option<Arc<Analysis>> {
    let max = i64::try_from(u64::from(f.sr).saturating_mul(dsp::MAX_ANALYSIS_SECONDS)).unwrap_or(i64::MAX);
    let len = (f.source_in + f.original).to_units_floor(f.r()) - f.source_in.to_units_floor(f.r());
    if !(0..=max).contains(&len) {
        return None;
    }
    // a provider with no media: only the cache can answer
    let none = |_: ItemId| -> Option<filmcraft_media::SharedSource> { None };
    crate::remix::analysis_with(&none, f.item, f.source_in, f.original, f.sr).ok()
}

/// The clip's analysis, reading the drive when it is not cached (the UI warms it on a worker first).
pub fn read(s: &Session, f: &Frame) -> Result<Arc<Analysis>> {
    crate::remix::analysis_with(&s.media.provider(s.project.clone(), s.services.clone()), f.item, f.source_in, f.original, f.sr)
}

/// Entries each cache keeps.
const KEEP: usize = 8;

type Cache<T> = Mutex<Vec<T>>;

fn remember<T>(c: &Cache<T>, entry: T) {
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    c.push(entry);
    if c.len() > KEEP {
        c.remove(0);
    }
}

struct TempoEntry(Weak<Analysis>, Tempo, Arc<Analysis>);

fn tempo_cache() -> &'static Cache<TempoEntry> {
    static C: OnceLock<Cache<TempoEntry>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// `base` read at `tempo` (cached; `Normal` is `base` itself). Plain refusal when the grid cannot
/// be halved or doubled.
pub fn at_tempo(base: &Arc<Analysis>, tempo: Tempo) -> std::result::Result<Arc<Analysis>, String> {
    if tempo == Tempo::Normal {
        return Ok(base.clone());
    }
    {
        let c = tempo_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = c.iter().find(|e| e.1 == tempo && e.0.upgrade().is_some_and(|b| Arc::ptr_eq(&b, base))) {
            return Ok(e.2.clone());
        }
    }
    let a = Arc::new(music::with_tempo(base, tempo).map_err(|e| format!("cannot read the music at {} tempo: {e}", tempo.id()))?);
    remember(tempo_cache(), TempoEntry(Arc::downgrade(base), tempo, a.clone()));
    Ok(a)
}

struct SectionEntry(Weak<Analysis>, Arc<Vec<Section>>);

fn section_cache() -> &'static Cache<SectionEntry> {
    static C: OnceLock<Cache<SectionEntry>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The sections of `a` (cached).
pub fn sections(a: &Arc<Analysis>) -> Arc<Vec<Section>> {
    {
        let c = section_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = c.iter().find(|e| e.0.upgrade().is_some_and(|b| Arc::ptr_eq(&b, a))) {
            return e.1.clone();
        }
    }
    let v = Arc::new(music::sections(a));
    remember(section_cache(), SectionEntry(Arc::downgrade(a), v.clone()));
    v
}

struct ChoiceEntry(Weak<Analysis>, String, Arc<Vec<Choice>>);

fn choice_cache() -> &'static Cache<ChoiceEntry> {
    static C: OnceLock<Cache<ChoiceEntry>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The choices for fitting `a` to `target` samples with `rules` (cached by everything they depend on).
pub fn choices(a: &Arc<Analysis>, target: i64, params: Params, r: &Rules) -> std::result::Result<Arc<Vec<Choice>>, String> {
    let key = format!("{target}|{}|{}|{r:?}", params.segments, params.variations);
    {
        let c = choice_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = c.iter().find(|e| e.1 == key && e.0.upgrade().is_some_and(|b| Arc::ptr_eq(&b, a))) {
            return Ok(e.2.clone());
        }
    }
    let v = Arc::new(rules::choices(a, target, params, r, CHOICES).map_err(|e| e.0)?);
    remember(choice_cache(), ChoiceEntry(Arc::downgrade(a), key, v.clone()));
    Ok(v)
}

/// The fit the settings choose: the best (choice 0), or the choice they name.
pub fn chosen(a: &Arc<Analysis>, target: i64, params: Params, r: &Rules, choice: usize) -> std::result::Result<Fit, String> {
    if choice == 0 {
        return rules::fit(a, target, params, r).map_err(|e| e.0);
    }
    let all = choices(a, target, params, r)?;
    all.get(choice).map(|c| c.fit.clone()).ok_or_else(|| match all.len() {
        1 => "there is only one choice for this fit (0)".to_string(),
        n => format!("there are only {n} choices for this fit (0 to {})", n - 1),
    })
}

// ------------------------------------------------------------------------------------- storing

/// The fade (seconds) the settings give the joint `from -> to` (file seconds), if any.
pub fn fade_of(s: &Settings, from: f64, to: f64) -> Option<f64> {
    s.fades.iter().find(|f| same(f.from, from) && same(f.to, to)).map(|f| f.fade)
}

/// A fit ready to store: the plan, the length it was asked for and the sliders it was made with.
#[derive(Clone, Debug)]
pub struct Planned {
    pub fit: Fit,
    pub target: Tick,
    pub params: Params,
}

/// Store `p` on clip `c` as one undo step `label`: its plan as the stock remix state, the
/// settings (fades kept only for joints the plan still has) and the fades the render needs.
/// Refuses to run into the next clip on the track, as the stock remix.
pub fn apply(s: &mut Session, label: &str, c: ClipId, f: &Frame, p: &Planned, settings: &Settings) -> Result<()> {
    let r = f.r();
    let (fit, target, params) = (&p.fit, p.target, p.params);
    let plan = &fit.plan;
    let pieces: Vec<TickPiece> =
        plan.pieces.iter().map(|p| TickPiece { src: f.source_in + Tick::from_units(p.src, r), len: Tick::from_units(p.len, r) }).collect();
    let xfade = Tick::from_units(plan.xfade, r);
    let rm = Remix { target, segments: params.segments, variations: params.variations, original: f.original, xfade, pieces };
    let mut keep = settings.clone();
    let cuts: Vec<(f64, f64)> = plan.cuts().iter().map(|&(a, b)| (f.src_secs(a), f.src_secs(b))).collect();
    keep.fades.retain(|jf| cuts.iter().any(|&(a, b)| same(a, jf.from) && same(b, jf.to)));
    let per_joint: Vec<Tick> = cuts.iter().map(|&(a, b)| fade_of(&keep, a, b).map_or(xfade, Tick::from_seconds_f64)).collect();
    let joints = if per_joint.iter().all(|t| *t == xfade) { Vec::new() } else { per_joint };
    let end = Tick::from_units(fit.end_fade, r);
    let json = serde_json::to_string(&keep).map_err(|e| EngineError::Other(format!("storing the fit settings: {e}")))?;
    let dur = Tick::from_units(plan.len(), r);
    s.edit_sequence(label, move |q, _, _| {
        let (tid, it) = q.find_item(c).ok_or_else(|| EngineError::Other("no such clip".into()))?;
        let start = it.start;
        let tr = q.track(tid).ok_or_else(|| EngineError::Other("no such track".into()))?;
        if let Some(next) = tr.items.iter().filter(|i| i.id != c && i.start >= start).map(|i| i.start).min()
            && start + dur > next
        {
            return Err(EngineError::Other(format!("not enough room: the fitted music ({:.2} s) would run into the next clip on {}", dur.seconds(), tr.name)));
        }
        let (_, it) = q.find_item_mut(c).ok_or_else(|| EngineError::Other("no such clip".into()))?;
        it.duration = dur;
        it.speed = 1.0;
        it.reverse = false;
        rm.store(it);
        filmcraft_render::hyprcut_fit::set_fades(it, &joints, end);
        filmcraft_render::hyprcut_fit::set_settings(it, Some(json));
        if let Some(t) = q.track_mut(tid) {
            t.sort();
        }
        Ok(())
    })
}
