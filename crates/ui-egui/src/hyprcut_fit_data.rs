//! Fit music wave 2: the data the fit lane draws (Jesper Makes fork, 16 Dec 2026).
//!
//! The engine answers four read-only questions about a fitted music clip (the contract is in
//! our design notes on music fit, 16 Dec 2026, "Wave 2"): `hyprcut.music.fit.info`, `.ghost`, `.match`,
//! and the changing commands `hyprcut.music.fit` (with keep, skip, hits, ending, tempo, choice) and
//! `hyprcut.music.fit.joint`. Every reply is read here into typed structs, and nowhere else.
//!
//! While the engine has no answer yet (the music is still being analysed) or its answer fails, the
//! lane gets **stand-ins**: data made from what the clip already has (its pieces, from
//! `filmcraft_render::remix`, and the tempo the last fit reported). Every stand-in is marked
//! `stand_in: true` and the inspector shows a small "preview data" note while any is on screen.
//! (Until 19 Dec 2026 a check for the engine's commands chose between the two; the commands are
//! always there, so the check went, with the old way of moving a joint without them.)
//!
//! All times are seconds: `source` is a position in the music file, `film` is sequence time.

use filmcraft_project::TrackItem;
use filmcraft_render::remix::Remix;
use serde_json::Value;

/// A named stretch of the track (intro, A, B…).
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub name: String,
    pub start: f64,
    pub end: f64,
}

/// The music file as the analysis heard it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    /// Where the analysed span starts in the file (the clip's source In) and how long it is.
    pub start: f64,
    pub seconds: f64,
    pub bpm: f64,
    pub beats: Vec<f64>,
    pub bars: Vec<f64>,
    pub sections: Vec<Section>,
}

impl Source {
    pub fn end(&self) -> f64 {
        self.start + self.seconds
    }
    /// The length of one bar, from the grid (4 beats at the tempo when there is no grid).
    pub fn bar_len(&self) -> f64 {
        match self.bars.as_slice() {
            [a, b, ..] if b > a => b - a,
            _ => 240.0 / self.bpm.max(1.0),
        }
    }
}

/// One piece of the fitted clip: `len` seconds of the file from `source`, heard from `film`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub source: f64,
    pub len: f64,
    pub film: f64,
}

impl Piece {
    pub fn source_end(&self) -> f64 {
        self.source + self.len
    }
}

/// A joint between piece `index` and the next one.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub index: usize,
    /// Where it is heard.
    pub film: f64,
    /// The source it leaves (the end of piece `index`) and the one it jumps to.
    pub from: f64,
    pub to: f64,
    /// The crossfade, seconds.
    pub fade: f64,
    /// Whether both sides sit on a bar line.
    pub on_bars: bool,
    /// A plain warning ("a step here: listen, or fade longer"), when the planner has one.
    pub warn: Option<String>,
    /// How well the two sides match, 0 to 1 (`None` from a stand-in).
    pub score: Option<f32>,
    /// Moved by hand: the planner keeps it where he put it.
    pub pinned: bool,
}

impl Joint {
    /// How much of the track the jump leaves out (negative when it jumps back and repeats).
    pub fn skips(&self) -> f64 {
        self.to - self.from
    }
}

/// A hit point: the music at `source` is heard at film time `film`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub source: f64,
    pub film: f64,
}

/// How the fit ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ending {
    /// The track's own ending (the default).
    #[default]
    Own,
    /// On a downbeat, with a fade out.
    Fade,
}

/// Half or double the detected tempo, when the beat grid is wrong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tempo {
    Half,
    #[default]
    Normal,
    Double,
}

impl Tempo {
    pub fn key(self) -> &'static str {
        match self {
            Tempo::Half => "half",
            Tempo::Normal => "normal",
            Tempo::Double => "double",
        }
    }
    fn parse(s: &str) -> Tempo {
        match s {
            "half" => Tempo::Half,
            "double" => Tempo::Double,
            _ => Tempo::Normal,
        }
    }
}

/// The fit settings stored with the clip; a later fit keeps them unless a call changes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub keep: Vec<(f64, f64)>,
    pub skip: Vec<(f64, f64)>,
    pub hits: Vec<Hit>,
    pub ending: Ending,
    /// The fade out of a `Fade` ending, seconds.
    pub fade: f64,
    pub tempo: Tempo,
    pub choice: usize,
}

/// The clip as fitted now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub seconds: f64,
    pub pieces: Vec<Piece>,
    pub joints: Vec<Joint>,
    pub settings: Settings,
    /// The fade-out at the end, seconds (0 = the track's own ending).
    pub end_fade: f64,
    /// How far the fit is off the length asked for, seconds.
    pub length_error: f64,
    /// How well the whole fit plays, 0 to 1 (`None` from a stand-in).
    pub score: Option<f32>,
}

/// One of the three fits of the same length he can pick from.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub index: usize,
    pub description: String,
    pub pieces: Vec<Piece>,
    pub length_error: f64,
}

/// What `hyprcut.music.fit.info` says about a clip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub source: Source,
    /// `None` for a clip that is not fitted.
    pub fit: Option<Fit>,
    pub choices: Vec<Choice>,
    /// Made here from wave 1's data, not by the engine.
    pub stand_in: bool,
}

/// The answer to `hyprcut.music.fit.info`.
#[derive(Clone, Debug, PartialEq)]
pub enum InfoReply {
    /// The track has not been analysed yet: warm it on the worker, then ask again.
    NeedsAnalysis,
    Info(Box<Info>),
}

/// What a joint would give if it moved (`hyprcut.music.fit.ghost`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ghost {
    pub pieces: Vec<Piece>,
    pub score: f64,
    pub stand_in: bool,
    /// Why the joint cannot move that far (then `pieces` is empty).
    pub refused: Option<String>,
}

/// How well a joint matches `beats` beats away from where it is (`hyprcut.music.fit.match`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchBar {
    pub beats: i32,
    pub score: f32,
    /// False where the joint cannot be moved to (drawn hatched, never as a good match).
    pub possible: bool,
}

// --- reading replies -----------------------------------------------------------------------------

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite())
}

fn nums(v: &Value, k: &str) -> Vec<f64> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect()).unwrap_or_default()
}

fn spans(v: &Value, k: &str) -> Vec<(f64, f64)> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    let (s, e) = (p.first()?.as_f64()?, p.get(1)?.as_f64()?);
                    (s.is_finite() && e.is_finite() && e > s).then_some((s, e))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn pieces(v: Option<&Value>) -> Vec<Piece> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let (source, len, film) = (num(p, "source")?, num(p, "len")?, num(p, "film")?);
                    (len > 0.0).then_some(Piece { source, len, film })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn settings(v: Option<&Value>) -> Settings {
    let Some(v) = v else { return Settings::default() };
    let hits = v
        .get("hits")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|h| Some(Hit { source: num(h, "source")?, film: num(h, "film")? })).collect())
        .unwrap_or_default();
    Settings {
        keep: spans(v, "keep"),
        skip: spans(v, "skip"),
        hits,
        ending: if v.get("ending").and_then(Value::as_str) == Some("fade") { Ending::Fade } else { Ending::Own },
        fade: num(v, "fade").unwrap_or(2.0),
        tempo: Tempo::parse(v.get("tempo").and_then(Value::as_str).unwrap_or("normal")),
        choice: v.get("choice").and_then(Value::as_u64).unwrap_or(0) as usize,
    }
}

/// Read a reply of `hyprcut.music.fit.info`.
pub fn parse_info(v: &Value) -> Result<InfoReply, String> {
    if v.get("needsAnalysis").and_then(Value::as_bool) == Some(true) {
        return Ok(InfoReply::NeedsAnalysis);
    }
    let s = v.get("source").ok_or("the reply has no source")?;
    let seconds = num(s, "seconds").filter(|x| *x > 0.0).ok_or("the source has no length")?;
    let sections = s
        .get("sections")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| Some(Section { name: x.get("name")?.as_str()?.to_string(), start: num(x, "start")?, end: num(x, "end")? })).collect())
        .unwrap_or_default();
    let source = Source {
        start: num(s, "start").unwrap_or(0.0),
        seconds,
        bpm: num(s, "bpm").unwrap_or(120.0),
        beats: nums(s, "beats"),
        bars: nums(s, "bars"),
        sections,
    };
    let fit = v.get("fit").filter(|f| !f.is_null()).map(|f| Fit {
        seconds: num(f, "seconds").unwrap_or(0.0),
        pieces: pieces(f.get("pieces")),
        joints: f
            .get("joints")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .enumerate()
                    .filter_map(|(i, j)| {
                        Some(Joint {
                            index: j.get("index").and_then(Value::as_u64).map_or(i, |x| x as usize),
                            film: num(j, "film")?,
                            from: num(j, "from")?,
                            to: num(j, "to")?,
                            fade: num(j, "fade").unwrap_or(0.0),
                            on_bars: j.get("bars").map(|b| b.as_bool().unwrap_or_else(|| b.as_f64().is_some())).unwrap_or(false),
                            warn: j.get("warn").and_then(Value::as_str).filter(|w| !w.is_empty()).map(str::to_string),
                            score: num(j, "score").map(|x| (x as f32).clamp(0.0, 1.0)),
                            pinned: j.get("pinned").and_then(Value::as_bool).unwrap_or(false),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        settings: settings(f.get("settings")),
        end_fade: num(f, "endFade").unwrap_or(0.0),
        length_error: num(f, "lengthError").unwrap_or(0.0),
        score: num(f, "score").map(|x| (x as f32).clamp(0.0, 1.0)),
    });
    let choices = v
        .get("choices")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .enumerate()
                .map(|(i, c)| Choice {
                    index: c.get("index").and_then(Value::as_u64).map_or(i, |x| x as usize),
                    description: c.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                    pieces: pieces(c.get("pieces")),
                    length_error: num(c, "lengthError").unwrap_or(0.0),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(InfoReply::Info(Box::new(Info { source, fit, choices, stand_in: false })))
}

/// Read a reply of `hyprcut.music.fit.ghost`.
pub fn parse_ghost(v: &Value) -> Result<Ghost, String> {
    if v.get("possible").and_then(Value::as_bool) == Some(false) {
        let why = v.get("reason").and_then(Value::as_str).unwrap_or("the joint cannot move that far").to_string();
        return Ok(Ghost { pieces: Vec::new(), score: 0.0, stand_in: false, refused: Some(why) });
    }
    let ps = pieces(v.get("pieces"));
    if ps.is_empty() {
        return Err("the ghost has no pieces".into());
    }
    Ok(Ghost { pieces: ps, score: num(v, "score").unwrap_or(0.0), stand_in: false, refused: None })
}

/// What `hyprcut.music.fit.preview` says a length gives: the fit its release stores.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewReply {
    /// The track has not been analysed yet: warm it, sketch meanwhile.
    NeedsAnalysis,
    /// The fit would be refused, and why.
    Refused(String),
    /// The pieces and the line that says what plays.
    Plan { pieces: Vec<Piece>, description: String, score: Option<f32> },
}

/// Read a reply of `hyprcut.music.fit.preview`.
pub fn parse_preview(v: &Value) -> Result<PreviewReply, String> {
    if v.get("needsAnalysis").and_then(Value::as_bool) == Some(true) {
        return Ok(PreviewReply::NeedsAnalysis);
    }
    if v.get("possible").and_then(Value::as_bool) == Some(false) {
        return Ok(PreviewReply::Refused(v.get("reason").and_then(Value::as_str).unwrap_or("the music cannot be fitted to this length").to_string()));
    }
    let ps = pieces(v.get("pieces"));
    if ps.is_empty() {
        return Err("the preview has no pieces".into());
    }
    let description = v.get("description").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(PreviewReply::Plan { pieces: ps, description, score: num(v, "score").map(|x| (x as f32).clamp(0.0, 1.0)) })
}

/// How much better (0 to 1) a neighbouring bar's match must score before a held joint leans to it.
pub const LEAN_MARGIN: f32 = 0.15;

/// The bars a held joint moves when the pointer is `exact` bars from where it was: the bar under
/// the pointer, unless a bar within one bar of the pointer matches clearly better (by
/// [`LEAN_MARGIN`]), or the bar under the pointer cannot be planned and that one can. Never back
/// to where it was (0) once the pointer has left it. `score(n)`: how well the joint matches `n`
/// bars along, `None` where it cannot go. Returns the bars and whether it leaned.
pub fn lean(exact: f64, score: &mut dyn FnMut(i32) -> Option<f32>) -> (i32, bool) {
    let n = exact.round() as i32;
    if n == 0 || !exact.is_finite() {
        return (0, false);
    }
    let here = score(n);
    let mut best: Option<(i32, f32)> = None;
    for k in [n - 1, n + 1] {
        if k == 0 || (f64::from(k) - exact).abs() > 1.0 {
            continue;
        }
        let Some(sk) = score(k) else { continue };
        let clear = here.is_none_or(|h| sk >= h + LEAN_MARGIN);
        if clear && best.is_none_or(|(_, b)| sk > b) {
            best = Some((k, sk));
        }
    }
    best.map_or((n, false), |(k, _)| (k, true))
}

/// Read a reply of `hyprcut.music.fit.match`: a list, or an object with a `bars` list.
pub fn parse_match(v: &Value) -> Result<Vec<MatchBar>, String> {
    let list = v.as_array().or_else(|| v.get("bars").and_then(Value::as_array)).ok_or("the match reply is not a list")?;
    Ok(list
        .iter()
        .filter_map(|b| {
            Some(MatchBar {
                beats: b.get("beats")?.as_i64()? as i32,
                score: (num(b, "score")? as f32).clamp(0.0, 1.0),
                possible: b.get("possible").and_then(Value::as_bool).unwrap_or(true),
            })
        })
        .collect())
}

// --- stand-ins (until the engine answers the wave 2 commands) -----------------------------------

/// The pieces a clip plays now, in film time, from its stored wave 1 plan. Empty when not fitted.
pub fn pieces_of(it: &TrackItem) -> Vec<Piece> {
    if !filmcraft_render::remix::is_remixed(it) {
        return Vec::new();
    }
    let Some(rm) = Remix::of(it) else { return Vec::new() };
    let mut film = it.start.seconds();
    rm.pieces
        .iter()
        .map(|p| {
            let here = film;
            film += p.len.seconds();
            Piece { source: p.src.seconds(), len: p.len.seconds(), film: here }
        })
        .collect()
}

/// The joints between `pieces`, with the clip's crossfade.
pub fn joints_of(pieces: &[Piece], fade: f64, bars: &[f64]) -> Vec<Joint> {
    pieces
        .windows(2)
        .enumerate()
        .map(|(i, w)| {
            let (a, b) = (w[0], w[1]);
            let on = |t: f64| bars.iter().any(|x| (x - t).abs() < 0.03);
            Joint {
                index: i,
                film: b.film,
                from: a.source_end(),
                to: b.source,
                fade,
                on_bars: on(a.source_end()) && on(b.source),
                warn: None,
                score: None,
                pinned: false,
            }
        })
        .collect()
}

/// A beat grid at `bpm` over `[start, end)`, laid so that `anchor` falls on a beat; and its bars
/// (every fourth beat, counted from the first beat at or after `start`).
pub fn grid(start: f64, end: f64, bpm: f64, anchor: f64) -> (Vec<f64>, Vec<f64>) {
    let beat = 60.0 / bpm.clamp(20.0, 400.0);
    let phase = (anchor - start).rem_euclid(beat);
    let n = ((end - start - phase) / beat).floor().max(0.0) as usize + 1;
    let beats: Vec<f64> = (0..n).map(|i| start + phase + i as f64 * beat).filter(|t| *t < end).collect();
    // the bar line count is anchored too: the anchor is a downbeat
    let first = ((anchor - start - phase) / beat).round() as i64;
    let bars = beats.iter().enumerate().filter(|(i, _)| (*i as i64 - first).rem_euclid(4) == 0).map(|(_, t)| *t).collect();
    (beats, bars)
}

/// Stand-in sections: the track cut at every 16 bars, the first called intro and the last outro.
pub fn stand_in_sections(source: &Source) -> Vec<Section> {
    let bars = &source.bars;
    let mut cuts: Vec<f64> = vec![source.start];
    cuts.extend(bars.iter().skip(16).step_by(16).copied().filter(|t| *t > source.start + 1.0 && *t < source.end() - 4.0));
    cuts.push(source.end());
    let n = cuts.len() - 1;
    cuts.windows(2)
        .enumerate()
        .map(|(i, w)| {
            let name = if i == 0 {
                "intro".to_string()
            } else if i + 1 == n && n > 2 {
                "outro".to_string()
            } else {
                char::from(b'A' + ((i - 1) % 26) as u8).to_string()
            };
            Section { name, start: w[0], end: w[1] }
        })
        .collect()
}

fn nearest(bars: &[f64], t: f64) -> f64 {
    bars.iter().copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).unwrap_or(t)
}

/// A quick plan of `target` seconds from the span `[start, start + seconds)`, cut on `bars`: the
/// intro kept up to a bar about `intro_share` of the way in, the end of the track kept, and when
/// the music must grow, a middle stretch repeated. Not the engine's planner (it does not listen
/// for matching beats); it shows the shape of a fit while the edge is dragged.
pub fn quick_plan(source: &Source, target: f64, intro_share: f64, film_start: f64) -> Vec<Piece> {
    let (s0, s1) = (source.start, source.end());
    let total = source.seconds;
    if target <= 0.0 || total <= 0.0 {
        return Vec::new();
    }
    let bars = &source.bars;
    let mut out = Vec::new();
    let mut film = film_start;
    let mut push = |source: f64, len: f64, out: &mut Vec<Piece>| {
        if len > 1e-6 {
            out.push(Piece { source, len, film });
            film += len;
        }
    };
    if (target - total).abs() < 1e-3 {
        push(s0, total, &mut out);
        return out;
    }
    if target < total {
        // intro up to a bar, then the end of the track: the jump leaves on a bar line and lands
        // where the length needs it (the engine's planner also matches the landing to a beat)
        let a = nearest(bars, s0 + (target * intro_share).clamp(0.0, target)).clamp(s0, s0 + target);
        let tail = target - (a - s0);
        push(s0, a - s0, &mut out);
        push(s1 - tail, tail, &mut out);
        return out;
    }
    // longer: the whole track up to a bar three quarters in, a middle loop, and the end
    let a = nearest(bars, s0 + total * 0.75);
    let m = nearest(bars, s0 + total * 0.25).min(a - 1.0).max(s0);
    let tail = s1 - a;
    push(s0, a - s0, &mut out);
    let mut left = target - (a - s0) - tail;
    let loop_len = (a - m).max(1.0);
    let mut guard = 0;
    while left > 1e-6 && guard < 400 {
        let len = left.min(loop_len);
        // the last loop starts later, so it still ends where the next piece picks up
        push(a - len, len, &mut out);
        left -= len;
        guard += 1;
    }
    push(a, tail, &mut out);
    out
}

/// Pieces with joint `j` moved `d` seconds later (earlier when negative): piece `j` plays on
/// longer, the next one starts that much further into its stretch; the length stays.
pub fn moved(pieces: &[Piece], j: usize, d: f64) -> Vec<Piece> {
    let mut ps = pieces.to_vec();
    if j + 1 >= ps.len() {
        return ps;
    }
    let d = d.clamp(-(ps[j].len - 0.05), ps[j + 1].len - 0.05);
    ps[j].len += d;
    ps[j + 1].source += d;
    ps[j + 1].len -= d;
    ps[j + 1].film += d;
    ps
}

/// Stand-in info for a clip that the engine cannot describe yet: its own pieces, a beat grid at
/// `bpm` (120 when no fit has reported one) laid on its first joint, and sections every 16 bars.
pub fn stand_in_info(it: &TrackItem, bpm: Option<f64>) -> Info {
    let rm = Remix::of(it).filter(|_| filmcraft_render::remix::is_remixed(it));
    let start = it.source_in.seconds();
    let original = rm.as_ref().map_or(it.duration, |r| r.original).seconds().max(0.1);
    let ps = pieces_of(it);
    let anchor = ps.get(1).map_or(start, |p| p.source);
    let bpm = bpm.unwrap_or(120.0);
    let (beats, bars) = grid(start, start + original, bpm, anchor);
    let mut source = Source { start, seconds: original, bpm, beats, bars, sections: Vec::new() };
    source.sections = stand_in_sections(&source);
    let fade = rm.as_ref().map_or(0.0, |r| r.xfade.seconds());
    let fit = (!ps.is_empty()).then(|| Fit {
        seconds: it.duration.seconds(),
        joints: joints_of(&ps, fade, &source.bars),
        pieces: ps.clone(),
        settings: Settings { fade: 2.0, ..Settings::default() },
        end_fade: 0.0,
        length_error: 0.0,
        score: None,
    });
    let choices = if ps.is_empty() { Vec::new() } else { stand_in_choices(&source, &ps, it.start.seconds()) };
    Info { source, fit, choices, stand_in: true }
}

/// Stand-in choices: the fit as it is, then the same length with the intro ending at other bars.
fn stand_in_choices(source: &Source, now: &[Piece], film_start: f64) -> Vec<Choice> {
    let target: f64 = now.iter().map(|p| p.len).sum();
    let mut out = vec![Choice { index: 0, description: describe(source, now), pieces: now.to_vec(), length_error: 0.0 }];
    for share in [0.25, 0.55, 0.15, 0.7] {
        let ps = quick_plan(source, target, share, film_start);
        if ps.len() < 2 || out.iter().any(|c| same_cuts(&c.pieces, &ps)) {
            continue;
        }
        let err = ps.iter().map(|p| p.len).sum::<f64>() - target;
        out.push(Choice { index: out.len(), description: describe(source, &ps), pieces: ps, length_error: err });
    }
    out
}

fn same_cuts(a: &[Piece], b: &[Piece]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x.source - y.source).abs() < 0.05 && (x.len - y.len).abs() < 0.05)
}

/// "intro, C, own ending": the sections a plan's pieces start in, in order, without repeats.
pub fn describe(source: &Source, pieces: &[Piece]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for p in pieces {
        let mid = p.source + p.len.min(4.0) / 2.0;
        if let Some(s) = source.sections.iter().find(|s| mid >= s.start && mid < s.end)
            && names.last() != Some(&s.name.as_str())
        {
            names.push(&s.name);
        }
    }
    // the outro is the track's own ending
    if names.last() == Some(&"outro") {
        names.pop();
    }
    let mut d = names.join(", ");
    if !d.is_empty() {
        d.push_str(", ");
    }
    d.push_str("own ending");
    d
}

/// Stand-in ghost: what moving joint `j` by `bars` bars gives, worked out by [`moved`].
pub fn stand_in_ghost(source: &Source, pieces: &[Piece], j: usize, bars: i32) -> Ghost {
    Ghost { pieces: moved(pieces, j, f64::from(bars) * source.bar_len()), score: 0.0, stand_in: true, refused: None }
}

/// Stand-in match bars: for k beats around joint `j`, how alike the loudness is on both sides of
/// the jump over one beat, from the waveform peaks (`peaks`: (min, max) per `per_second`).
pub fn stand_in_match(source: &Source, joint: &Joint, peaks: &[(f32, f32)], per_second: f64) -> Vec<MatchBar> {
    let beat = 60.0 / source.bpm.max(1.0);
    let level = |t: f64| {
        let a = ((t * per_second).max(0.0)) as usize;
        let b = (((t + beat) * per_second).max(0.0) as usize).max(a + 1);
        let s: f32 = peaks.iter().skip(a).take(b - a).map(|(lo, hi)| hi.abs().max(lo.abs())).sum();
        s / (b - a) as f32
    };
    (-16..=16)
        .map(|k| {
            let d = f64::from(k) * beat;
            let (x, y) = (level(joint.from + d - beat), level(joint.to + d));
            let score = 1.0 - (x - y).abs() / x.max(y).max(1e-4);
            MatchBar { beats: k, score: score.clamp(0.0, 1.0), possible: true }
        })
        .collect()
}

/// Whole bars a joint dragged `d` seconds moves.
pub fn bars_moved(source: &Source, d: f64) -> i32 {
    let bar = source.bar_len();
    if bar <= 0.0 {
        return 0;
    }
    (d / bar).round() as i32
}

/// Where a joint dragged `d` seconds lands in the source: on a bar line, or with `off_beat` (Alt)
/// exactly where the pointer is.
pub fn snapped_from(source: &Source, from: f64, d: f64, off_beat: bool) -> f64 {
    if off_beat { from + d } else { from + f64::from(bars_moved(source, d)) * source.bar_len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn src() -> Source {
        let (beats, bars) = grid(0.0, 360.0, 111.0, 0.0);
        let mut s = Source { start: 0.0, seconds: 360.0, bpm: 111.0, beats, bars, sections: Vec::new() };
        s.sections = stand_in_sections(&s);
        s
    }

    #[test]
    fn hyprcut_fit_info_reads_the_contract_and_says_when_it_needs_analysis() {
        assert_eq!(parse_info(&json!({"needsAnalysis": true})), Ok(InfoReply::NeedsAnalysis));
        let v = json!({
            "source": {"seconds": 360.0, "bpm": 111.0, "beats": [0.0, 0.54], "bars": [0.0, 2.16], "sections": [{"name": "intro", "start": 0.0, "end": 20.0}]},
            "fit": {"seconds": 60.0,
                    "pieces": [{"source": 0.0, "len": 21.9, "film": 0.0}, {"source": 174.5, "len": 38.1, "film": 21.9}],
                    "joints": [{"index": 0, "film": 21.9, "from": 21.9, "to": 174.5, "fade": 0.04, "bars": true, "warn": "a step here"}],
                    "settings": {"keep": [[154.0, 193.5]], "skip": [[310.2, 315.0]], "hits": [{"source": 176.1, "film": 24.0}], "ending": "fade", "fade": 1.5, "tempo": "double", "choice": 2}},
            "choices": [{"index": 0, "description": "intro, C, own ending", "pieces": [], "lengthError": 0.1}]
        });
        let Ok(InfoReply::Info(i)) = parse_info(&v) else { panic!("a full reply reads") };
        assert!(!i.stand_in);
        let f = i.fit.expect("a fit");
        assert_eq!(f.pieces.len(), 2);
        assert_eq!(f.joints[0].warn.as_deref(), Some("a step here"));
        assert!(f.joints[0].on_bars);
        assert!(f.joints[0].skips() > 150.0, "the jump leaves most of the track out");
        assert_eq!(f.settings.keep, vec![(154.0, 193.5)]);
        assert_eq!(f.settings.ending, Ending::Fade);
        assert_eq!(f.settings.tempo, Tempo::Double);
        assert_eq!(f.settings.hits.len(), 1);
        assert_eq!(i.choices[0].description, "intro, C, own ending");
        // a reply with no usable source is refused, not read as an empty track
        assert!(parse_info(&json!({"fit": {}})).is_err());
        assert!(parse_info(&json!({"source": {"seconds": 0}})).is_err());
    }

    #[test]
    fn hyprcut_fit_ghost_and_match_read_and_refuse_junk() {
        let g = parse_ghost(&json!({"pieces": [{"source": 1.0, "len": 2.0, "film": 0.0}], "score": 0.7})).expect("reads");
        assert_eq!(g.pieces.len(), 1);
        assert!(parse_ghost(&json!({"pieces": []})).is_err());
        let m = parse_match(&json!([{"beats": -1, "score": 0.5}, {"beats": 0, "score": 3.0}])).expect("reads");
        assert_eq!(m.len(), 2);
        assert!(m[1].score <= 1.0, "a score is kept inside 0 to 1");
        assert!(parse_match(&json!({"bars": [{"beats": 2, "score": 0.1}]})).is_ok_and(|m| m.len() == 1));
        assert!(parse_match(&json!("nope")).is_err());
        // what the planner cannot do is said, not drawn as a result or a good match
        let no = parse_ghost(&json!({"possible": false, "reason": "the track ends first"})).expect("reads");
        assert!(no.pieces.is_empty() && no.refused.as_deref() == Some("the track ends first"));
        let m = parse_match(&json!([{"beats": 3, "score": 0.9, "possible": false}, {"beats": 1, "score": 0.4}])).expect("reads");
        assert!(!m[0].possible && m[1].possible);
    }

    #[test]
    fn hyprcut_fit_stand_in_comes_from_the_clips_own_pieces() {
        let s = |x: f64| filmcraft_time::Tick::from_seconds_f64(x);
        let mut it = crate::hyprcut_widgets::test_clip(1, 1000.0, 7000.0); // 10 s to 70 s
        let rm = Remix {
            target: s(60.0),
            segments: 50.0,
            variations: 50.0,
            original: s(360.0),
            xfade: s(0.04),
            pieces: vec![filmcraft_render::remix::TickPiece { src: s(0.0), len: s(21.9) }, filmcraft_render::remix::TickPiece { src: s(174.5), len: s(38.1) }],
        };
        rm.store(&mut it);
        let i = stand_in_info(&it, Some(111.0));
        assert!(i.stand_in, "marked, so the inspector can say so");
        let f = i.fit.expect("fitted");
        assert_eq!(f.joints.len(), 1);
        assert!((f.joints[0].film - 31.9).abs() < 1e-6, "the joint in film time: the clip starts at 10 s");
        assert!((f.joints[0].to - 174.5).abs() < 1e-6);
        assert!(i.source.bars.iter().any(|b| (b - 174.5).abs() < 1e-6), "the grid is laid on the jump");
        assert!(!i.choices.is_empty() && i.choices[0].pieces == f.pieces, "choice 1 is the fit as it is");
        assert!(i.choices.iter().all(|c| (c.pieces.iter().map(|p| p.len).sum::<f64>() - 60.0).abs() < 0.5), "every choice keeps the length");
    }

    #[test]
    fn hyprcut_fit_joint_drags_snap_to_bars_unless_off_the_beat() {
        let s = src();
        let bar = s.bar_len();
        assert!((bar - 240.0 / 111.0).abs() < 1e-6);
        let from = s.bars[10];
        let landed = snapped_from(&s, from, bar * 1.3, false);
        assert!(s.bars.iter().any(|b| (b - landed).abs() < 1e-6), "a drag lands on a bar line");
        assert_eq!(bars_moved(&s, bar * 1.3), 1);
        assert_eq!(bars_moved(&s, -bar * 2.6), -3);
        assert_eq!(bars_moved(&s, bar * 0.4), 0, "less than half a bar stays put");
        let free = snapped_from(&s, from, bar * 1.3, true);
        assert!((free - (from + bar * 1.3)).abs() < 1e-9, "Alt leaves it where the pointer is");
    }

    #[test]
    fn hyprcut_fit_a_held_joint_leans_to_a_clearly_better_bar_near_the_pointer() {
        // bar 2 matches at 3 %, bar 3 at 80 %, bar 1 at 40 %; bar 5 cannot be planned
        let table = |n: i32| match n {
            1 => Some(0.40),
            2 => Some(0.03),
            3 => Some(0.80),
            4 => Some(0.85),
            6 => Some(0.90),
            _ => None,
        };
        let mut asked = Vec::new();
        let mut score = |n: i32| {
            asked.push(n);
            table(n)
        };
        // the pointer a little past bar 2 leans to bar 3, the clearly better match on its side
        assert_eq!(lean(2.3, &mut score), (3, true));
        // on the other side of bar 2 the neighbour in reach is bar 1, better by more than the margin
        assert_eq!(lean(1.8, &mut score), (1, true));
        // bar 4 beats bar 3 by less than the margin: the bar under the pointer stays
        assert_eq!(lean(3.3, &mut score), (3, false));
        // a bar that cannot be planned gives way to a neighbour that can
        assert_eq!(lean(5.2, &mut score), (6, true));
        // never back home, and nothing to lean on before the pointer leaves it
        assert_eq!(lean(1.2, &mut |n| if n == 0 { Some(1.0) } else { Some(0.1) }), (1, false));
        assert_eq!(lean(0.3, &mut score), (0, false));
        // a neighbour more than a bar from the pointer is out of reach
        assert_eq!(lean(-2.4, &mut |n| if n == -1 { Some(0.99) } else { Some(0.05) }), (-2, false));
        assert!(asked.iter().all(|n| *n != 0), "where it was is never asked");
    }

    #[test]
    fn hyprcut_fit_preview_reads_the_plan_refusal_or_waiting() {
        assert_eq!(parse_preview(&json!({"needsAnalysis": true})), Ok(PreviewReply::NeedsAnalysis));
        assert!(matches!(parse_preview(&json!({"possible": false, "reason": "too short"})), Ok(PreviewReply::Refused(r)) if r == "too short"));
        let v = json!({"possible": true, "pieces": [{"source": 0.0, "len": 20.0, "film": 5.0}, {"source": 300.0, "len": 40.0, "film": 25.0}], "description": "intro, own ending · 1 joint", "score": 0.7});
        let Ok(PreviewReply::Plan { pieces, description, .. }) = parse_preview(&v) else { panic!("a plan reads") };
        assert_eq!(pieces.len(), 2);
        assert!(description.contains("1 joint"));
        assert!(parse_preview(&json!({"possible": true, "pieces": []})).is_err(), "no pieces is not a plan");
    }

    #[test]
    fn hyprcut_fit_quick_plan_makes_the_length_with_cuts_on_bars() {
        let s = src();
        for target in [30.0, 60.0, 173.0, 359.0, 500.0, 1000.0] {
            let ps = quick_plan(&s, target, 0.4, 5.0);
            let len: f64 = ps.iter().map(|p| p.len).sum();
            assert!((len - target).abs() < 1e-6, "{target}: {len}");
            assert!((ps[0].film - 5.0).abs() < 1e-9 && ps.windows(2).all(|w| (w[0].film + w[0].len - w[1].film).abs() < 1e-6), "pieces tile the clip");
            assert!(ps.iter().all(|p| p.source >= s.start - 1e-6 && p.source_end() <= s.end() + 1e-6), "inside the track");
            assert!((ps.last().map_or(0.0, |p| p.source_end()) - s.end()).abs() < 1e-6, "the track's own ending");
            assert!(ps.len() >= 2, "a fit has a joint");
        }
    }

    #[test]
    fn hyprcut_fit_moving_a_joint_keeps_the_length() {
        let ps = vec![Piece { source: 0.0, len: 20.0, film: 0.0 }, Piece { source: 170.0, len: 40.0, film: 20.0 }];
        let m = moved(&ps, 0, 4.0);
        assert!((m.iter().map(|p| p.len).sum::<f64>() - 60.0).abs() < 1e-9);
        assert!((m[0].len - 24.0).abs() < 1e-9 && (m[1].source - 174.0).abs() < 1e-9, "piece one goes on, piece two starts later in its stretch");
        let far = moved(&ps, 0, 100.0);
        assert!(far[1].len > 0.0, "never past the next piece's end");
        assert_eq!(moved(&ps, 1, 3.0), ps, "the last piece has no joint after it");
    }
}
