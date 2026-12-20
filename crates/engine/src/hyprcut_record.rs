//! The Record page (Jesper, 16 Dec 2026): a teleprompter that runs the voice-over session.
//!
//! It loads the film's script, shows one line (a sentence or two) at a time in big text, records
//! it, asks for it once more, checks each take and asks again when a take clipped, was cut short or
//! was too quiet, then moves on by itself after 1.2 s of quiet. Jesper only reads. Every take is its
//! own mono WAV in the film's box, `2-sound/vo/raw/chNN/chNN-lNNN-tK.wav`, and a line per take goes
//! to `2-sound/vo/raw/takes.jsonl` (chapter, line, text, take, verdict, file), so a second session
//! starts where the last one stopped and vocut can read what was meant.
//!
//! | command | does |
//! |---|---|
//! | `record.page` | open or close the page (`{"open":bool}`) |
//! | `record.open` | load the script (`{"script":path?,"box":dir?}`, off the UI thread) |
//! | `record.chapter` | pick the chapter to read (`{"n":1-based}`) |
//! | `record.start` | count in and start reading the chosen chapter (`{"line":1-based?}`) |
//! | `record.pump` | read the input, move the session on (the page calls it every frame) |
//! | `record.again` / `record.back` / `record.skip` / `record.keep` | R, Left, Right, K |
//! | `record.pause` / `record.stop` / `record.test` | Space, Esc, T (mic test: meter only) |
//! | `record.listen` | play the chapter's good takes in order (`{"line":1-based?}`; while listening: jump there) |
//! | `record.listenStop` | stop listening, back to the card it came from |
//! | `record.redo` | read one line of the chapter twice again, then back to the card (`{"line":1-based}`) |
//! | `record.state` | everything the page draws, and `hasScript` / `hasTakes` for Start and the tab (null until looked) |
//! | `record.import` | copy a `.md` or `.txt` script into the box's `script` folder and load it (`{"path":file}`) |
//! | `record.paste` | write pasted text as a new script in the box's `script` folder and load it (`{"text":...}`) |
//! | `record.folder` | make the box's `script` folder if it is missing and name it, for the file manager |
//! | `record.intro` | show or hide what the page is for (`{"open":bool?}`) |
//!
//! The page follows the open film: when the session's film moves to another box (open, new, save
//! as), [`follow_film`] stops what runs, forgets the old box and loads the new one's script.
//!
//! The input is the session's voice-over input ([`crate::voiceover::AudioInput`]: cpal on the desktop,
//! a synthetic one headless). No command here touches a drive on the calling thread (HYPRCUT.md
//! rule 7): the script is read and the takes are written by two worker threads, and
//! [`record.pump`] collects their answers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, str_p, u64_p};
use crate::voiceover::{AudioInput, SyntheticInput};
use crate::{Result, Session};

/// The longest line on screen, in characters. Longer sentences are cut at a comma.
pub const MAX_LINE: usize = 170;
/// Quiet after the voice that ends a take (Jesper's design: "moves on by itself after 1.2 s").
pub const END_QUIET_S: f64 = 1.2;
/// The count-in before the first line, in seconds.
pub const COUNT_IN_S: f64 = 3.0;
/// The rate asked of the input.
const RATE: u32 = 48_000;
/// Reading speed used to guess how long a line takes (words a second).
const WORDS_PER_S: f64 = 2.6;
/// A take shorter than this share of the guessed reading time was cut short.
const SHORT_SHARE: f64 = 0.5;
/// A take whose loudest sample is under this was too quiet (-30 dBFS).
const QUIET_PEAK: f32 = 0.0316;
/// A sample this loud counts as clipped.
const CLIP_LEVEL: f32 = 0.999;
/// Clipped runs (of one or more samples) before a take counts as clipped.
const CLIP_RUNS: usize = 3;
/// No voice for this long in a take pauses the session.
const NO_VOICE_PAUSE_S: f64 = 20.0;
/// Kept before the first voice and after the last one, in seconds.
const PAD_BEFORE_S: f64 = 0.5;
const PAD_AFTER_S: f64 = 0.6;

// --------------------------------------------------------------------------------- the script

/// A script as the page reads it: chapters of screen-sized lines.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Script {
    pub title: String,
    pub chapters: Vec<Chapter>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Chapter {
    pub title: String,
    pub lines: Vec<String>,
}

/// Reads a markdown script: `# title`, `## chapter`, paragraphs of voice-over. Text before the first
/// chapter heading is a note to the reader and is left out, as are rules (`---`), whole-line
/// italics (the chapter subtitles), quotes, comments and lines in square brackets. Without any `##`
/// the whole text is one chapter.
pub fn parse_script(md: &str) -> Script {
    let mut title = String::new();
    let has_chapters = md.lines().any(|l| l.trim_start().starts_with("## "));
    let mut chapters: Vec<Chapter> = Vec::new();
    if !has_chapters {
        chapters.push(Chapter { title: "script".into(), lines: Vec::new() });
    }
    let mut para = String::new();
    let flush = |para: &mut String, chapters: &mut Vec<Chapter>| {
        let text = clean(para);
        para.clear();
        if let Some(c) = chapters.last_mut()
            && !text.is_empty()
        {
            c.lines.extend(split_paragraph(&text, MAX_LINE));
        }
    };
    let mut in_comment = false;
    for raw in md.lines() {
        let l = raw.trim();
        if in_comment {
            in_comment = !l.contains("-->");
            continue;
        }
        if l.starts_with("<!--") {
            in_comment = !l.contains("-->");
            continue;
        }
        if let Some(h) = l.strip_prefix("## ") {
            flush(&mut para, &mut chapters);
            chapters.push(Chapter { title: clean(h), lines: Vec::new() });
            continue;
        }
        if let Some(h) = l.strip_prefix("# ") {
            flush(&mut para, &mut chapters);
            if title.is_empty() {
                title = clean(h);
            }
            continue;
        }
        let skip = l.starts_with('#')
            || l.starts_with('>')
            || l.chars().all(|c| matches!(c, '-' | '*' | '_' | '=')) && !l.is_empty()
            || l.len() > 1 && (l.starts_with('*') && l.ends_with('*') || l.starts_with('_') && l.ends_with('_'))
            || l.starts_with('[') && l.ends_with(']');
        if l.is_empty() || skip {
            flush(&mut para, &mut chapters);
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(l);
    }
    flush(&mut para, &mut chapters);
    chapters.retain(|c| !c.lines.is_empty());
    Script { title, chapters }
}

/// Markdown emphasis and list marks out, spaces made single.
fn clean(s: &str) -> String {
    let s = s.trim_start_matches(|c: char| c == '-' || c == '+' || c.is_whitespace());
    let s: String = s.chars().filter(|c| !matches!(c, '*' | '_' | '`')).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A paragraph in screen-sized lines: whole sentences packed up to `max` characters; a sentence
/// longer than that cut at the commas nearest to even pieces (at a space when it has no comma).
pub fn split_paragraph(text: &str, max: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    for s in sentences(text) {
        if s.chars().count() <= max {
            pieces.push(s);
        } else {
            pieces.extend(cut_long(&s, max));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for p in pieces {
        match out.last_mut() {
            Some(last) if last.chars().count() + 1 + p.chars().count() <= max => {
                last.push(' ');
                last.push_str(&p);
            }
            _ => out.push(p),
        }
    }
    out
}

/// Sentences: a cut after `.`, `?` or `!` (and any closing quote or bracket) before a space.
fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        if matches!(chars[i], '.' | '?' | '!') {
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '"' | '\'' | ')' | '”' | '’' | '.' | '?' | '!') {
                j += 1;
            }
            if j >= chars.len() || chars[j].is_whitespace() {
                let s: String = chars[start..j].iter().collect();
                let s = s.trim().to_string();
                if !s.is_empty() {
                    out.push(s);
                }
                start = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    let rest: String = chars[start.min(chars.len())..].iter().collect();
    if !rest.trim().is_empty() {
        out.push(rest.trim().to_string());
    }
    out
}

/// One long sentence in pieces of at most `max` characters, cut from the front: each cut after the
/// comma (or semicolon, colon or dash) nearest to an even share of what is left, else at the space
/// nearest to it.
fn cut_long(s: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let max = max.max(8);
    let mut out = Vec::new();
    let mut from = 0;
    while n - from > max {
        let rest = n - from;
        let goal = from + rest / rest.div_ceil(max);
        let window = from + 1..(from + max).min(n - 1);
        let after_space = |i: &usize| chars.get(i + 1).is_some_and(|c| c.is_whitespace());
        let comma = window
            .clone()
            .filter(|i| matches!(chars[*i], ',' | ';' | ':' | '—' | '–') && after_space(i))
            .min_by_key(|i| i.abs_diff(goal))
            .filter(|i| i.abs_diff(goal) <= max / 3);
        let space = || window.clone().filter(|i| chars[*i].is_whitespace()).min_by_key(|i| i.abs_diff(goal)).map(|i| i.saturating_sub(1));
        let at = comma.or_else(space).unwrap_or(from + max - 1);
        let piece: String = chars[from..=at].iter().collect();
        if !piece.trim().is_empty() {
            out.push(piece.trim().to_string());
        }
        from = at + 1;
    }
    let piece: String = chars[from..].iter().collect();
    if !piece.trim().is_empty() {
        out.push(piece.trim().to_string());
    }
    out
}

/// Words in a line (for the reading time guess and the "clipped near" word).
fn words(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

// ------------------------------------------------------------------------------- the listening

/// Finds the end of a reading: voice heard, then [`END_QUIET_S`] of quiet. Works in 20 ms windows
/// of RMS against a threshold set from the room's own quiet during the count-in.
#[derive(Clone, Debug)]
pub struct Endpoint {
    rate: u32,
    win: usize,
    acc: f64,
    acc_n: usize,
    /// Threshold in dBFS: a window louder than this is voice.
    pub threshold_db: f64,
    voice_s: f64,
    quiet_s: f64,
    elapsed_s: f64,
    /// Seconds into the take of the first and the last voiced window.
    pub first_voice: Option<f64>,
    pub last_voice: Option<f64>,
}

impl Endpoint {
    pub fn new(rate: u32, threshold_db: f64) -> Self {
        let rate = rate.max(1);
        Self {
            rate,
            win: (rate as usize / 50).max(1),
            acc: 0.0,
            acc_n: 0,
            threshold_db,
            voice_s: 0.0,
            quiet_s: 0.0,
            elapsed_s: 0.0,
            first_voice: None,
            last_voice: None,
        }
    }

    /// Feeds samples; true once the reading has ended.
    pub fn feed(&mut self, samples: &[f32]) -> bool {
        let mut ended = false;
        for &x in samples {
            self.acc += f64::from(x) * f64::from(x);
            self.acc_n += 1;
            if self.acc_n == self.win {
                let db = db((self.acc / self.win as f64).sqrt());
                let dt = self.win as f64 / f64::from(self.rate);
                if db > self.threshold_db {
                    self.voice_s += dt;
                    self.quiet_s = 0.0;
                    self.first_voice.get_or_insert(self.elapsed_s);
                    self.last_voice = Some(self.elapsed_s + dt);
                } else {
                    self.quiet_s += dt;
                }
                self.elapsed_s += dt;
                self.acc = 0.0;
                self.acc_n = 0;
                if self.heard() && self.quiet_s >= END_QUIET_S {
                    ended = true;
                }
            }
        }
        ended
    }

    /// Voice was heard (at least a fifth of a second of it).
    pub fn heard(&self) -> bool {
        self.voice_s >= 0.2
    }

    pub fn voice_seconds(&self) -> f64 {
        self.voice_s
    }

    pub fn elapsed(&self) -> f64 {
        self.elapsed_s
    }
}

fn db(rms: f64) -> f64 {
    20.0 * rms.max(1e-9).log10()
}

/// The voice threshold from the room's quiet: 20 dB over the quiet (its 20th percentile window),
/// never under -50 dBFS nor over -30 dBFS.
pub fn threshold_from_room(samples: &[f32], rate: u32) -> f64 {
    let win = (rate as usize / 50).max(1);
    let mut levels: Vec<f64> =
        samples.chunks(win).filter(|c| c.len() == win).map(|c| db((c.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / win as f64).sqrt())).collect();
    if levels.is_empty() {
        return -42.0;
    }
    levels.sort_by(f64::total_cmp);
    let floor = levels[levels.len() / 5];
    (floor + 20.0).clamp(-50.0, -30.0)
}

/// What the check said about a take.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "verdict", rename_all = "camelCase")]
pub enum Verdict {
    Good,
    /// Clipped; `word` is the word of the line at about that moment.
    Clipped {
        at: f64,
        word: String,
    },
    /// The voice lasted under [`SHORT_SHARE`] of the guessed reading time.
    Short,
    /// The loudest sample was under -30 dBFS.
    Quiet,
}

impl Verdict {
    pub fn good(&self) -> bool {
        matches!(self, Verdict::Good)
    }
    /// What the page says when it asks again.
    pub fn ask(&self) -> String {
        match self {
            Verdict::Good => String::new(),
            Verdict::Clipped { word, .. } if !word.is_empty() => format!("clipped on \"{word}\" · one more time"),
            Verdict::Clipped { .. } => "clipped · one more time".into(),
            Verdict::Short => "that was cut short · one more time".into(),
            Verdict::Quiet => "too quiet · closer to the mic, one more time".into(),
        }
    }
}

/// Checks one take of `line`. `voice` is the voiced span the endpoint found (seconds into the take).
pub fn check_take(samples: &[f32], rate: u32, line: &str, voice: Option<(f64, f64)>, voice_seconds: f64) -> Verdict {
    let rate = f64::from(rate.max(1));
    let peak = samples.iter().fold(0f32, |m, x| m.max(x.abs()));
    let mut runs = 0;
    let mut first_clip = None;
    let mut inside = false;
    for (i, x) in samples.iter().enumerate() {
        let hot = x.abs() >= CLIP_LEVEL;
        if hot && !inside {
            runs += 1;
            first_clip.get_or_insert(i);
        }
        inside = hot;
    }
    if runs >= CLIP_RUNS {
        let at = first_clip.unwrap_or(0) as f64 / rate;
        let w = words(line);
        let word = match voice {
            Some((a, b)) if b > a && !w.is_empty() => {
                let share = ((at - a) / (b - a)).clamp(0.0, 0.999);
                w.get((share * w.len() as f64) as usize).map(|s| s.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).unwrap_or_default()
            }
            _ => String::new(),
        };
        return Verdict::Clipped { at, word };
    }
    if peak < QUIET_PEAK {
        return Verdict::Quiet;
    }
    let expected = words(line).len() as f64 / WORDS_PER_S;
    if expected >= 2.0 && voice_seconds < expected * SHORT_SHARE {
        return Verdict::Short;
    }
    Verdict::Good
}

// ------------------------------------------------------------------------------- the session

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// No script yet.
    #[default]
    Empty,
    /// The script is being read off the drive.
    Loading,
    /// The start card: script loaded, waiting for Space.
    Ready,
    /// The meter runs, nothing is kept (T).
    MicTest,
    CountIn,
    /// A take is recording.
    Take,
    Paused,
    /// The chapter's last line is in.
    ChapterDone,
    /// The chapter's good takes play back, one line after the other (L).
    Listen,
}

/// What the page asks for above the line.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "cue", rename_all = "camelCase")]
pub enum Cue {
    #[default]
    Read,
    OnceMore,
    Again {
        why: String,
    },
}

/// One take as written to `takes.jsonl`.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeRecord {
    pub chapter: usize,
    pub line: usize,
    pub take: u32,
    pub text: String,
    pub verdict: String,
    pub kept: bool,
    pub file: String,
    pub seconds: f64,
}

/// What the loader thread found.
struct Loaded {
    script_path: String,
    script: Script,
    candidates: Vec<String>,
    takes: Vec<TakeRecord>,
    /// What the loader did before it read (a script copied or pasted in), for the card.
    note: String,
    /// What the film's script item does with the text read from a file.
    into_film: IntoFilm,
}

/// The film's script item is the one script. A file read by the page becomes it.
#[derive(Clone, Debug, Default, PartialEq)]
enum IntoFilm {
    /// The text came from the film's script item.
    #[default]
    Nothing,
    /// A film without a script item adopts the script found in its folder (older films).
    IfNone { text: String, name: String },
    /// A file the person brought in replaces the film's script.
    Replace { text: String, name: String },
}

/// Why the loader found nothing to read.
struct LoadErr {
    /// The box has no script at all (as opposed to one that could not be read).
    missing: bool,
    msg: String,
}

impl From<String> for LoadErr {
    fn from(msg: String) -> Self {
        Self { missing: false, msg }
    }
}

/// The Record page's session state (in [`Session::hyprcut_record`]).
pub struct Recorder {
    pub page_open: bool,
    pub phase: Phase,
    pub cue: Cue,
    pub script: Script,
    pub script_path: String,
    pub candidates: Vec<String>,
    /// The film's box and where the takes go.
    pub film_box: String,
    pub out_dir: String,
    pub chapter: usize,
    pub line: usize,
    /// 1 or 2: which of the two readings this is.
    pub round: u8,
    /// Takes written per (chapter, line), for the next file's number.
    pub takes: Vec<TakeRecord>,
    pub message: String,
    pub error: String,
    /// The input's level in this pass, 0..1 peak, and the loudest since the take began.
    pub level: f32,
    pub take_peak: f32,
    pub rate: u32,
    countin_left: usize,
    room: Vec<f32>,
    threshold_db: f64,
    buf: Vec<f32>,
    endpoint: Option<Endpoint>,
    /// The last bad take, which K keeps.
    last_bad: Option<usize>,
    loading: Option<mpsc::Receiver<std::result::Result<Loaded, LoadErr>>>,
    writer: Option<mpsc::Sender<WriteJob>>,
    written: Option<mpsc::Receiver<Written>>,
    /// Takes handed to the writer whose answer has not come back.
    pub pending_writes: usize,
    /// Takes the writer could not put in the box, audio and all, tried again with the next take,
    /// at Esc and at quit (RE-03). A copy of each is already in [`Recorder::rescue`] when there is one.
    failed: Vec<WriteJob>,
    /// Where a take that cannot reach the box is copied at once: `rescued-takes` in the data folder.
    rescue: Option<PathBuf>,
    pub recorded_seconds: f64,
    /// Listening back (L): what plays and where it is.
    pub listen: Listen,
    /// A line read again from a card (`record.redo`): the card to go back to after its two readings.
    pub redo: Option<Phase>,
    /// The box of the session's film when the page last loaded (None: an unsaved film). When the
    /// session's film moves to another box, [`follow_film`] starts the page over.
    follows: Option<PathBuf>,
    /// The box has no script yet (the page explains itself and offers ways in).
    pub missing: bool,
    /// What the page is for, shown on the start card (`record.intro`).
    pub intro: bool,
    folder: Option<mpsc::Receiver<std::result::Result<String, String>>>,
    /// The script folder, made and ready to show in the file manager (the UI takes it).
    pub folder_ready: Option<String>,
    /// Whether the film's box has a script and takes, page open or not (`hasScript`, `hasTakes`).
    uses: Uses,
}

/// Whether the open film uses Record: its box has a script, takes, or both. Looked up by a worker
/// when a film opens and again every [`USES_RECHECK`] (a script dropped in the box in the file
/// manager), so Start's tile and the top bar's tab know without the page being open.
#[derive(Default)]
struct Uses {
    has_script: Option<bool>,
    has_takes: Option<bool>,
    asked: Option<web_time::Instant>,
    looking: Option<mpsc::Receiver<(bool, bool)>>,
}

/// How often the box is looked at again for a script or takes.
const USES_RECHECK: std::time::Duration = std::time::Duration::from_secs(15);

impl Default for Recorder {
    fn default() -> Self {
        Self {
            page_open: false,
            phase: Phase::Empty,
            cue: Cue::Read,
            script: Script::default(),
            script_path: String::new(),
            candidates: Vec::new(),
            film_box: String::new(),
            out_dir: String::new(),
            chapter: 0,
            line: 0,
            round: 1,
            takes: Vec::new(),
            message: String::new(),
            error: String::new(),
            level: 0.0,
            take_peak: 0.0,
            rate: RATE,
            countin_left: 0,
            room: Vec::new(),
            threshold_db: -42.0,
            buf: Vec::new(),
            endpoint: None,
            last_bad: None,
            loading: None,
            writer: None,
            written: None,
            pending_writes: 0,
            failed: Vec::new(),
            rescue: None,
            recorded_seconds: 0.0,
            listen: Listen::default(),
            redo: None,
            follows: None,
            missing: false,
            intro: false,
            folder: None,
            folder_ready: None,
            uses: Uses::default(),
        }
    }
}

impl Recorder {
    /// The script folder is being made (`record.folder`): the page keeps pumping until it is.
    pub fn waiting_on_folder(&self) -> bool {
        self.folder.is_some()
    }

    /// The input is open (count-in, take, pause, mic test).
    pub fn live(&self) -> bool {
        matches!(self.phase, Phase::CountIn | Phase::Take | Phase::Paused | Phase::MicTest)
    }

    fn chapter_lines(&self) -> &[String] {
        self.script.chapters.get(self.chapter).map_or(&[], |c| c.lines.as_slice())
    }

    pub fn line_text(&self, at: usize) -> Option<&str> {
        self.chapter_lines().get(at).map(String::as_str)
    }

    /// Good (or kept) takes of a line.
    fn good_takes(&self, chapter: usize, line: usize) -> usize {
        self.takes
            .iter()
            .enumerate()
            .filter(|(i, t)| t.chapter == chapter && t.line == line && (t.verdict == "good" || t.kept) && !self.failed.iter().any(|j| j.index == *i))
            .count()
    }

    /// Takes not in the box (written log-only lines left out).
    pub fn unsaved_takes(&self) -> usize {
        self.failed.iter().filter(|j| !j.path.as_os_str().is_empty() || j.index != usize::MAX).count()
    }

    /// A line is done with two good takes.
    pub fn line_done(&self, chapter: usize, line: usize) -> bool {
        self.good_takes(chapter, line) >= 2
    }

    /// The first line of `chapter` that is not done (its length when all are).
    pub fn first_open(&self, chapter: usize) -> usize {
        let n = self.script.chapters.get(chapter).map_or(0, |c| c.lines.len());
        (0..n).find(|&l| !self.line_done(chapter, l)).unwrap_or(n)
    }

    fn next_take_number(&self, chapter: usize, line: usize) -> u32 {
        self.takes.iter().filter(|t| t.chapter == chapter && t.line == line).map(|t| t.take).max().unwrap_or(0) + 1
    }
}

/// One take in the listening: the line, the take and where it sits in [`ListenAudio::samples`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenTake {
    pub line: usize,
    pub take: u32,
    pub text: String,
    pub file: String,
    /// First sample and length in [`ListenAudio::samples`], at [`ListenAudio::rate`].
    pub start: u64,
    pub len: u64,
}

/// The chapter's takes read off the drive into one mono buffer, with a short gap between them.
/// The audio output plays it and moves [`ListenAudio::at`]; the session reads `at` to know which
/// line is heard, and a jump writes it.
pub struct ListenAudio {
    pub rate: u32,
    pub samples: Vec<f32>,
    /// The next sample to play.
    pub at: AtomicU64,
    /// The output has played from it: from then on `at` moves with the sound, not the clock.
    pub heard: AtomicBool,
}

impl ListenAudio {
    /// Fills an output buffer of `ch` interleaved channels at `out_rate` from `at`, and moves `at`.
    /// Past the end it plays silence.
    pub fn fill(&self, buf: &mut [f32], ch: usize, out_rate: u32) {
        self.heard.store(true, Ordering::Relaxed);
        let step = f64::from(self.rate.max(1)) / f64::from(out_rate.max(1));
        let start = self.at.load(Ordering::Relaxed) as f64;
        let mut pos = start;
        for frame in buf.chunks_mut(ch.max(1)) {
            let i = pos as usize;
            let f = (pos - i as f64) as f32;
            let x0 = self.samples.get(i).copied().unwrap_or(0.0);
            let x1 = self.samples.get(i + 1).copied().unwrap_or(0.0);
            frame.fill(x0 + (x1 - x0) * f);
            pos += step;
        }
        // a jump made while this buffer was filled wins
        let _ = self.at.compare_exchange(start as u64, pos as u64, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// Listening back to a chapter (L).
#[derive(Default)]
pub struct Listen {
    pub chapter: usize,
    pub takes: Vec<ListenTake>,
    pub audio: Option<Arc<ListenAudio>>,
    loading: Option<mpsc::Receiver<std::result::Result<(Vec<f32>, Vec<(u64, u64)>), String>>>,
    /// The card listening came from.
    back_to: Phase,
    /// Where to start once the audio is in (an index into `takes`).
    from: usize,
    /// Wall clock of the last pump, for moving `at` when no output plays it.
    last: Option<web_time::Instant>,
}

impl Listen {
    /// The take being heard (an index into `takes`).
    pub fn current(&self) -> usize {
        let Some(a) = &self.audio else { return self.from };
        let at = a.at.load(Ordering::Relaxed);
        self.takes.iter().rposition(|t| t.start <= at).unwrap_or(0)
    }

    fn total(&self) -> u64 {
        self.takes.last().map_or(0, |t| t.start + t.len)
    }

    fn jump(&mut self, i: usize) {
        self.from = i.min(self.takes.len().saturating_sub(1));
        if let (Some(a), Some(t)) = (&self.audio, self.takes.get(self.from)) {
            a.at.store(t.start, Ordering::Relaxed);
        }
    }
}

/// The gap between two takes in the listening, in seconds.
const LISTEN_GAP_S: f64 = 0.4;

/// Reads the takes into one buffer at [`RATE`] (the listening's worker thread).
fn load_listen(files: Vec<String>) -> std::result::Result<(Vec<f32>, Vec<(u64, u64)>), String> {
    use filmcraft_media::MediaSource as _;
    let gap = (LISTEN_GAP_S * f64::from(RATE)) as usize;
    let mut out: Vec<f32> = Vec::new();
    let mut spans = Vec::new();
    for f in files {
        let bytes = std::fs::read(&f).map_err(|e| format!("{f}: {e}"))?;
        let wav = filmcraft_media::wav::WavSource::parse(&f, Arc::from(bytes)).map_err(|e| e.to_string())?;
        let secs = wav.info().duration.0 as f64 / filmcraft_time::TICKS_PER_SECOND as f64;
        let frames = (secs * f64::from(RATE)) as usize;
        let buf = wav.audio(0, frames, RATE).map_err(|e| e.to_string())?;
        let mono = buf.channels.into_iter().next().unwrap_or_default();
        let start = out.len() as u64;
        spans.push((start, mono.len() as u64));
        out.extend_from_slice(&mono);
        out.extend(std::iter::repeat_n(0.0, gap));
    }
    Ok((out, spans))
}

struct WriteJob {
    index: usize,
    path: PathBuf,
    wav: Vec<u8>,
    log: PathBuf,
    record: TakeRecord,
}

/// The writer's answer: the take's file, or the job back (audio and all) with why it failed.
type Written = std::result::Result<(usize, String), (WriteJob, String)>;

/// The choice of take for a line, used by listening and by `record.place` alike (RE-03): the last
/// one kept by hand, else the last good one.
pub fn chosen<'a>(takes: impl IntoIterator<Item = &'a TakeRecord>) -> Option<&'a TakeRecord> {
    let (mut kept, mut good) = (None, None);
    for t in takes {
        if t.kept {
            kept = Some(t);
        } else if t.verdict == "good" {
            good = Some(t);
        }
    }
    kept.or(good)
}

/// Whether the box has a script and whether it has takes (`takes.jsonl`). Reads the drive: on a worker.
pub fn box_uses(film_box: &Path) -> (bool, bool) {
    crate::hyprcut_box::probe_layout(film_box); // film folder: plain or numbered box
    (!find_scripts(film_box).is_empty(), out_dir(film_box).join("takes.jsonl").is_file())
}

/// Whether the open film has a script and takes, as last found (None: not looked yet). Asks a
/// worker again when the answer is stale; never reads the drive itself.
pub fn uses(s: &mut Session) -> (Option<bool>, Option<bool>) {
    follow_film(s);
    let film_box = s.path.as_deref().and_then(film_box);
    // film folder: a worker learns whether the film is in a box; a shared folder is never looked in
    let shared = s.path.as_deref().and_then(crate::hyprcut_box::status).is_some_and(|c| !c.is_box());
    let r = &mut s.hyprcut_record;
    let u = &mut r.uses;
    if let Some(rx) = &u.looking
        && let Ok((script, takes)) = rx.try_recv()
    {
        u.looking = None;
        u.has_script = Some(script);
        u.has_takes = Some(takes);
    }
    // what this session did itself is known at once
    if !r.script.chapters.is_empty() {
        u.has_script = Some(true);
    }
    if !r.takes.is_empty() {
        u.has_takes = Some(true);
    }
    let stale = u.asked.is_none_or(|at| at.elapsed() >= USES_RECHECK);
    if let Some(film_box) = film_box.filter(|_| stale && u.looking.is_none() && !shared) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("hyprcut-record-uses".into()).spawn(move || {
            let _ = tx.send(box_uses(&film_box));
        });
        if spawned.is_ok() {
            u.looking = Some(rx);
            u.asked = Some(web_time::Instant::now());
        }
    }
    (u.has_script, u.has_takes)
}

/// The film's box: the folder above `hyprcut/` when the film lives there, else the film's folder.
pub fn film_box(project_path: &str) -> Option<PathBuf> {
    crate::hyprcut_box::box_dir(project_path) // film folder: one box function for every writer
}

/// Where the takes of a film go (`sound/vo/raw`, or `2-sound/vo/raw` in a numbered box).
pub fn out_dir(film_box: &Path) -> PathBuf {
    crate::hyprcut_box::box_subdir(film_box, crate::hyprcut_box::Role::VoRaw)
}

/// The folder in the box that scripts are copied and pasted into.
pub fn script_dir(film_box: &Path) -> PathBuf {
    crate::hyprcut_box::box_subdir(film_box, crate::hyprcut_box::Role::Script)
}

/// The box's own script folder: everything in it counts as a script.
const SCRIPT_DIR: &str = "script";

/// Files in the box that look like the script, newest first: any `.md` or `.txt` in its `script`
/// or `1-script` folder, and a `*script*.md` or `*script*.txt` in the box, `5-notes` or `story`
/// that is not the notes, fixes or cuts written about one.
fn find_scripts(film_box: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for sub in ["", "5-notes", "story", SCRIPT_DIR, "1-script"] {
        let Ok(rd) = std::fs::read_dir(film_box.join(sub)) else { continue };
        let own = sub == SCRIPT_DIR || sub == "1-script";
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let about = ["notes", "fixes", "cuts", "humanized"].iter().any(|w| name.contains(w));
            let text = name.ends_with(".md") || name.ends_with(".txt");
            if text && !name.starts_with('.') && (own || name.contains("script") && !about) {
                let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                found.push((t, p));
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p)| p).collect()
}

fn load(film_box: PathBuf, script: Option<PathBuf>, out: PathBuf) -> std::result::Result<Loaded, LoadErr> {
    let candidates = find_scripts(&film_box);
    // a file named outright (the start card's S) becomes the film's script; one found is adopted
    // only by a film with none yet
    let named = script.is_some();
    let path =
        script.or_else(|| candidates.first().cloned()).ok_or_else(|| LoadErr { missing: true, msg: format!("no script in {} yet", film_box.display()) })?;
    let md = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut l = loaded_from(&out, path.to_string_lossy().into_owned(), &md)?;
    l.candidates = candidates.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    l.into_film = if named { IntoFilm::Replace { text: md, name } } else { IntoFilm::IfNone { text: md, name } };
    Ok(l)
}

/// The page reads the film's script item; the takes still come from the drive (a worker).
fn load_text(out: PathBuf, shown: String, text: String) -> std::result::Result<Loaded, LoadErr> {
    loaded_from(&out, shown, &text)
}

/// `md` read as the page reads a script, with the takes already in `out`.
fn loaded_from(out: &Path, script_path: String, md: &str) -> std::result::Result<Loaded, LoadErr> {
    let path = &script_path;
    let parsed = parse_script(md);
    if parsed.chapters.is_empty() {
        return Err(format!("{path}: no lines to read in it").into());
    }
    let all: Vec<TakeRecord> = std::fs::read_to_string(out.join("takes.jsonl"))
        .map(|t| t.lines().filter_map(|l| serde_json::from_str::<TakeRecord>(l).ok()).collect())
        .unwrap_or_default();
    Ok(Loaded { script_path, script: parsed, candidates: Vec::new(), takes: fold_kept(all), note: String::new(), into_film: IntoFilm::Nothing })
}

/// Whether a file is a script the page reads (`.md` or `.txt`).
fn is_script_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"))
}

/// Copies a script into the box's `script` folder (the original stays where it is) and loads the
/// copy. A file already in that folder is loaded as it is.
fn import(film_box: PathBuf, src: PathBuf, out: PathBuf) -> std::result::Result<Loaded, LoadErr> {
    if !is_script_file(&src) {
        return Err(format!("{}: the page reads .md or .txt", src.display()).into());
    }
    // the file becomes the film's script; the save writes it into `script/` as a copy
    let _ = film_box;
    let md = std::fs::read_to_string(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    let mut l = loaded_from(&out, src.to_string_lossy().into_owned(), &md)?;
    let name = src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    l.note = format!("the film's script is now {}", src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    l.into_film = IntoFilm::Replace { text: md, name };
    Ok(l)
}

pub fn fold_kept(all: Vec<TakeRecord>) -> Vec<TakeRecord> {
    let mut takes: Vec<TakeRecord> = Vec::new();
    for t in all {
        if t.verdict == "kept" {
            if let Some(o) = takes.iter_mut().find(|o| o.chapter == t.chapter && o.line == t.line && o.take == t.take) {
                o.kept = true;
            }
        } else {
            takes.push(t);
        }
    }
    takes
}

/// The writer thread: one take at a time, never over an existing file, each followed by its line
/// in `takes.jsonl`. A take that cannot reach the box comes back whole (RE-03), after a copy of its
/// audio went to `rescue` when there is one.
fn spawn_writer(rescue: Option<PathBuf>) -> (mpsc::Sender<WriteJob>, mpsc::Receiver<Written>) {
    let (tx, rx) = mpsc::channel::<WriteJob>();
    let (done_tx, done_rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("record takes".into()).spawn(move || {
        for mut job in rx {
            let answer = match write_job(&mut job) {
                Ok(file) => Ok((job.index, file)),
                Err(e) => {
                    if let Some(dir) = &rescue {
                        rescue_copy(dir, &job);
                    }
                    Err((job, e))
                }
            };
            if done_tx.send(answer).is_err() {
                break;
            }
        }
    });
    (tx, done_rx)
}

/// Writes one take, then its line in `takes.jsonl`. Once the WAV is down, the job only appends its
/// line, so a retry never writes the audio twice.
fn write_job(job: &mut WriteJob) -> std::result::Result<String, String> {
    use std::io::Write as _;
    if !job.path.as_os_str().is_empty() {
        let dir = job.path.parent().ok_or("no folder")?.to_path_buf();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let stem = job.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut path = job.path.clone();
        let mut bump = 0;
        // `create_new`: two recorders on one box can never write into the same file
        let mut file = loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(f) => break f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && bump < 10_000 => {
                    bump += 1;
                    path = dir.join(format!("{stem}-{bump}.wav"));
                }
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        };
        if let Err(e) = file.write_all(&job.wav).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("{}: {e}", path.display()));
        }
        job.record.file = path.to_string_lossy().into_owned();
        job.path = PathBuf::new();
    }
    let line = serde_json::to_string(&job.record).map_err(|e| e.to_string())?;
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(&job.log).map_err(|e| format!("{}: {e}", job.log.display()))?;
    writeln!(log, "{line}").map_err(|e| format!("{}: {e}", job.log.display()))?;
    Ok(job.record.file.clone())
}

/// A take that could not reach the box goes to `dir` as it is, so it is on a disk at once.
fn rescue_copy(dir: &Path, job: &WriteJob) {
    if job.wav.is_empty() {
        return;
    }
    let name = job.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "take.wav".into());
    let _ = std::fs::create_dir_all(dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(format!("{stamp}-{name}"))).and_then(|mut f| {
        use std::io::Write as _;
        f.write_all(&job.wav)
    });
}

/// Hands the takes that failed back to the writer.
fn retry_failed(r: &mut Recorder) {
    let Some(w) = &r.writer else { return };
    for job in std::mem::take(&mut r.failed) {
        match w.send(job) {
            Ok(()) => r.pending_writes += 1,
            Err(mpsc::SendError(job)) => r.failed.push(job),
        }
    }
}

/// Quit (RE-03): every take queued or failed gets written before the process ends. Waits for the
/// writer (it is quitting: the window has nothing left to draw), retries what failed once, and
/// leaves what still fails in the rescue folder, where the writer already put it.
pub fn finish_writes(s: &mut Session) {
    poll_workers(s);
    retry_failed(&mut s.hyprcut_record);
    let deadline = web_time::Instant::now() + std::time::Duration::from_secs(60);
    while s.hyprcut_record.pending_writes > 0 {
        let Some(rx) = &s.hyprcut_record.written else { break };
        let left = deadline.saturating_duration_since(web_time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(answer) => on_written(&mut s.hyprcut_record, answer),
            Err(_) => break,
        }
    }
    poll_workers(s);
}

/// Whether takes are still on their way to the drive (quit waits for them).
pub fn writing(s: &Session) -> bool {
    s.hyprcut_record.pending_writes > 0
}

/// Collects the writer's answers without waiting (quit calls it every frame while it waits).
pub fn poll(s: &mut Session) {
    poll_workers(s);
}

fn on_written(r: &mut Recorder, answer: Written) {
    r.pending_writes = r.pending_writes.saturating_sub(1);
    match answer {
        Ok((i, file)) => {
            if let Some(t) = r.takes.get_mut(i) {
                t.file = file;
            }
            if r.failed.is_empty() && r.error.starts_with(NOT_SAVED) {
                r.error.clear();
            }
        }
        Err((mut job, e)) => {
            // kept by hand while it was on its way: its own line says so, whenever it lands
            if r.takes.get(job.index).is_some_and(|t| t.kept) {
                job.record.kept = true;
            }
            r.failed.push(job);
            let n = r.unsaved_takes();
            let kept = if r.rescue.is_some() { ", a copy is in the rescued-takes folder" } else { "" };
            r.error = format!("{NOT_SAVED} ({n}): {e}. They are kept{kept} and written with the next take, at Esc and at quit");
        }
    }
}

/// How the page's error starts while takes are not in the box.
const NOT_SAVED: &str = "takes not saved in the box";

// ------------------------------------------------------------------------------- the commands

fn input(s: &mut Session) -> &mut Box<dyn AudioInput> {
    s.voiceover.input.get_or_insert_with(|| Box::new(SyntheticInput::clicks()))
}

fn device(s: &Session) -> String {
    let vo = &s.prefs.voice_over;
    if vo.source.is_empty() { s.prefs.audio_hardware.default_input.clone() } else { vo.source.clone() }
}

fn open_input(s: &mut Session) -> Result<()> {
    if s.voiceover.recording() {
        return Err(bad("record.start", "a timeline voice-over is recording"));
    }
    let dev = device(s);
    let fmt = input(s).start(&dev, RATE).map_err(|e| bad("record.start", format!("the mic did not open: {e}")))?;
    s.hyprcut_record.rate = fmt.sample_rate.max(1);
    Ok(())
}

fn close_input(s: &mut Session) {
    if let Some(i) = s.voiceover.input.as_mut() {
        i.stop();
    }
}

/// The page follows the open film (call every frame, and before a command reads the page). When
/// the session's film now lives in another box than the one the page loaded for (another film
/// opened, a new one, the film saved somewhere else), the page stops what runs and starts over on
/// the new box: its script, its takes, its chapter. Takes still being written finish first, so
/// none is lost and none is counted for the wrong film.
pub fn follow_film(s: &mut Session) {
    let now = s.path.as_deref().and_then(film_box);
    if s.hyprcut_record.follows == now {
        return;
    }
    if s.hyprcut_record.live() {
        let _ = stop(s, &Value::Null);
    }
    if s.hyprcut_record.phase == Phase::Listen {
        let _ = listen_stop(s, &Value::Null);
    }
    poll_workers(s);
    if s.hyprcut_record.pending_writes > 0 {
        return; // the last takes of the old film are still being written: the next frame
    }
    let page_open = s.hyprcut_record.page_open;
    s.hyprcut_record = Recorder { page_open, follows: now.clone(), ..Recorder::default() };
    if page_open && now.is_some() {
        let _ = open_script(s, &json!({}));
    }
}

fn state(s: &mut Session, _p: &Value) -> Result<Value> {
    let (has_script, has_takes) = uses(s);
    let has_script = if crate::hyprcut_script::film_script(s).is_some() { Some(true) } else { has_script }; // one script per film
    let saved = s.path.is_some();
    let script_folder = s.path.as_deref().and_then(film_box).map(|b| script_dir(&b).to_string_lossy().into_owned()).unwrap_or_default();
    let r = &s.hyprcut_record;
    let chapters: Vec<Value> = r
        .script
        .chapters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let open = r.first_open(i);
            json!({"title": c.title, "lines": c.lines.len(), "done": open >= c.lines.len(), "firstOpen": open + 1,
                   "started": c.lines.iter().enumerate().any(|(l, _)| r.good_takes(i, l) > 0)})
        })
        .collect();
    let lines = r.chapter_lines().len();
    let at = |i: Option<usize>| i.and_then(|i| r.line_text(i)).unwrap_or("").to_string();
    let take = r.next_take_number(r.chapter, r.line);
    let chapter_takes: Vec<&TakeRecord> = r.takes.iter().filter(|t| t.chapter == r.chapter).collect();
    // the chapter's lines with their takes, for the redo list (only on the cards)
    let line_takes: Vec<Value> = if matches!(r.phase, Phase::Ready | Phase::ChapterDone) {
        r.chapter_lines()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({"line": i + 1, "text": t, "good": r.good_takes(r.chapter, i),
                       "takes": chapter_takes.iter().filter(|x| x.line == i).count()})
            })
            .collect()
    } else {
        Vec::new()
    };
    let listen = if r.phase == Phase::Listen {
        let ls = &r.listen;
        let i = ls.current();
        let rate = f64::from(ls.audio.as_ref().map_or(RATE, |a| a.rate));
        let at = ls.audio.as_ref().map_or(0, |a| a.at.load(Ordering::Relaxed));
        let text = |k: Option<usize>| k.and_then(|k| ls.takes.get(k)).map_or(String::new(), |t| t.text.clone());
        let t = ls.takes.get(i);
        json!({
            "loading": ls.audio.is_none(),
            "at": i + 1,
            "count": ls.takes.len(),
            "line": t.map_or(0, |t| t.line + 1),
            "take": t.map_or(0, |t| t.take),
            "file": t.map_or("", |t| t.file.as_str()),
            "text": text(Some(i)),
            "prev": text(i.checked_sub(1)),
            "next": text(Some(i + 1)),
            "position": at as f64 / rate,
            "total": ls.total() as f64 / rate,
            "lineFrom": t.map_or(0.0, |t| t.start as f64 / rate),
            "lineSeconds": t.map_or(0.0, |t| t.len as f64 / rate),
            "sound": ls.audio.as_ref().is_some_and(|a| a.heard.load(Ordering::Relaxed)),
        })
    } else {
        Value::Null
    };
    let unsaved = r.unsaved_takes();
    let mut out = json!({
        "pageOpen": r.page_open,
        "phase": r.phase,
        "cue": r.cue,
        "title": r.script.title,
        "scriptPath": r.script_path,
        "candidates": r.candidates,
        "box": r.film_box,
        "outDir": r.out_dir,
        "chapter": r.chapter + 1,
        "chapters": chapters,
        "line": r.line + 1,
        "lines": lines,
        "round": r.round,
        "take": take,
        "prev": at(r.line.checked_sub(1)),
        "current": at(Some(r.line)),
        "next": at(Some(r.line + 1)),
        "countIn": r.countin_left as f64 / f64::from(r.rate.max(1)),
        "level": r.level,
        "takePeak": r.take_peak,
        "elapsed": r.endpoint.as_ref().map_or(0.0, Endpoint::elapsed),
        "recordedSeconds": r.recorded_seconds,
        "linesDone": (0..lines).filter(|&l| r.line_done(r.chapter, l)).count(),
        "chapterTakes": chapter_takes.len(),
        "chapterGood": chapter_takes.iter().filter(|t| t.verdict == "good").count(),
        "chapterAsked": chapter_takes.iter().filter(|t| t.verdict != "good").count(),
        "chapterKept": chapter_takes.iter().filter(|t| t.kept).count(),
        "chapterSeconds": chapter_takes.iter().map(|t| t.seconds).sum::<f64>(),
        "pendingWrites": r.pending_writes,
        "redo": r.redo.is_some(),
        "lineTakes": line_takes,
        "listen": listen,
        "message": r.message,
        "error": r.error,
        "saved": saved,
        "missing": r.missing,
        "intro": r.intro,
        "scriptFolder": script_folder,
        "folderReady": r.folder_ready,
        "hasScript": has_script,
        "hasTakes": has_takes,
    });
    out["shared"] = crate::hyprcut_box::shared_state(s.path.as_deref()); // film folder: why Record writes nothing here
    out["unsavedTakes"] = json!(unsaved); // RE-03: takes not in the box yet (outside the macro: it is at its depth)
    Ok(out)
}

fn page(s: &mut Session, p: &Value) -> Result<Value> {
    follow_film(s);
    let open = bool_p(p, "open").unwrap_or(!s.hyprcut_record.page_open);
    if !open && s.hyprcut_record.live() {
        stop(s, &Value::Null)?;
    }
    if !open {
        listen_stop(s, &Value::Null)?;
    }
    s.hyprcut_record.page_open = open;
    // film folder: a film in a shared folder shows the move offer, not an error
    let shared = s.path.as_deref().and_then(crate::hyprcut_box::status_now).is_some_and(|c| !c.is_box());
    if open && s.hyprcut_record.phase == Phase::Empty && s.path.is_some() && !shared {
        open_script(s, &json!({}))?;
    }
    state(s, p)
}

/// The box a command works on: `box` when given, else the open film's.
fn box_for(s: &Session, p: &Value, cmd: &str) -> Result<PathBuf> {
    match str_p(p, "box") {
        Some(b) => {
            let b = PathBuf::from(b);
            crate::hyprcut_save::off_thread(|| crate::hyprcut_box::probe_layout(&b)); // film folder: its layout
            Ok(b)
        }
        None => crate::hyprcut_box::writable_box(s, cmd), // film folder: never a shared folder
    }
}

/// Runs `job` (it reads, and may first copy or write a script) on the `record script` thread; the
/// page shows "reading" until [`poll_workers`] takes the answer.
fn spawn_loader(
    s: &mut Session,
    cmd: &str,
    the_box: PathBuf,
    message: &str,
    job: impl FnOnce(PathBuf, PathBuf) -> std::result::Result<Loaded, LoadErr> + Send + 'static,
) -> Result<Value> {
    if s.hyprcut_record.live() {
        return Err(bad(cmd, "stop recording first"));
    }
    let out = out_dir(&the_box);
    let (tx, rx) = mpsc::channel();
    let (b, o) = (the_box.clone(), out.clone());
    std::thread::Builder::new()
        .name("record script".into())
        .spawn(move || {
            let _ = tx.send(job(b, o));
        })
        .map_err(|e| bad(cmd, e.to_string()))?;
    let follows = s.path.as_deref().and_then(film_box);
    let r = &mut s.hyprcut_record;
    r.follows = follows;
    r.film_box = the_box.to_string_lossy().into_owned();
    r.out_dir = out.to_string_lossy().into_owned();
    r.loading = Some(rx);
    r.phase = Phase::Loading;
    r.error.clear();
    r.message = message.into();
    Ok(json!({"loading": true, "box": r.film_box}))
}

fn open_script(s: &mut Session, p: &Value) -> Result<Value> {
    let b = box_for(s, p, "record.open")?;
    let script = str_p(p, "script").map(PathBuf::from);
    // the film's script item is the script; a file is read only when named or when the
    // film has none yet (an older film: the page then makes the item from it)
    if script.is_none()
        && let Some(it) = crate::hyprcut_script::film_script(s)
        && let Some(doc) = it.as_script()
    {
        let text = crate::hyprcut_script::plain_text(doc);
        let shown = crate::hyprcut_script::mirror_job(s).map_or_else(|| it.name.clone(), |j| j.path.to_string_lossy().into_owned());
        return spawn_loader(s, "record.open", b, "reading the script", move |_, o| load_text(o, shown, text));
    }
    spawn_loader(s, "record.open", b, "reading the script", move |b, o| load(b, script, o))
}

/// A `.md` or `.txt` becomes the film's script (the file stays where it is) and loads.
fn import_script(s: &mut Session, p: &Value) -> Result<Value> {
    let src = str_p(p, "path").map(PathBuf::from).ok_or_else(|| bad("record.import", "path: the .md or .txt to bring in"))?;
    if !is_script_file(&src) {
        return Err(bad("record.import", "the page reads .md or .txt"));
    }
    let b = box_for(s, p, "record.import")?;
    spawn_loader(s, "record.import", b, "reading the script", move |b, o| import(b, src, o))
}

/// Pasted text becomes the film's script and loads.
fn paste_script(s: &mut Session, p: &Value) -> Result<Value> {
    let text = str_p(p, "text").unwrap_or("").to_string();
    if text.split_whitespace().next().is_none() {
        return Err(bad("record.paste", "nothing to paste: copy the script's text first"));
    }
    if parse_script(&text).chapters.is_empty() {
        return Err(bad("record.paste", "no lines to read in that text"));
    }
    let b = box_for(s, p, "record.paste")?;
    // the pasted text becomes the film's script (one undo step); the save writes the file
    s.execute(crate::hyprcut_script::REPLACE, json!({"text": text, "name": "Pasted Script"}))?;
    let shown = crate::hyprcut_script::mirror_job(s).map_or_else(String::new, |j| j.path.to_string_lossy().into_owned());
    let text = crate::hyprcut_script::film_script(s).and_then(|it| it.as_script()).map(crate::hyprcut_script::plain_text).unwrap_or(text);
    let mut l = spawn_loader(s, "record.paste", b, "reading the pasted script", move |_, o| load_text(o, shown, text))?;
    l["pasted"] = json!(true);
    Ok(l)
}

/// Makes the box's `script` folder when it is missing (on a worker) and names it; the page then
/// shows it in the file manager.
fn script_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let dir = script_dir(&box_for(s, p, "record.folder")?);
    let (tx, rx) = mpsc::channel();
    let d = dir.clone();
    std::thread::Builder::new()
        .name("record folder".into())
        .spawn(move || {
            let _ = tx.send(std::fs::create_dir_all(&d).map(|()| d.to_string_lossy().into_owned()).map_err(|e| format!("{}: {e}", d.display())));
        })
        .map_err(|e| bad("record.folder", e.to_string()))?;
    s.hyprcut_record.folder = Some(rx);
    Ok(json!({"folder": dir.to_string_lossy()}))
}

/// Shows or hides what the page is for on the start card.
fn intro(s: &mut Session, p: &Value) -> Result<Value> {
    let r = &mut s.hyprcut_record;
    r.intro = bool_p(p, "open").unwrap_or(!r.intro);
    state(s, p)
}

fn pick_chapter(s: &mut Session, p: &Value) -> Result<Value> {
    let r = &mut s.hyprcut_record;
    if r.live() {
        return Err(bad("record.chapter", "stop recording first"));
    }
    let n = u64_p(p, "n").ok_or_else(|| bad("record.chapter", "n is 1-based"))? as usize;
    if n == 0 || n > r.script.chapters.len() {
        return Err(bad("record.chapter", format!("the script has {} chapters", r.script.chapters.len())));
    }
    r.chapter = n - 1;
    r.line = r.first_open(r.chapter).min(r.chapter_lines().len().saturating_sub(1));
    r.phase = Phase::Ready;
    state(s, p)
}

fn start(s: &mut Session, p: &Value) -> Result<Value> {
    if !matches!(s.hyprcut_record.phase, Phase::Ready | Phase::ChapterDone | Phase::MicTest) {
        return Err(bad("record.start", "load a script first"));
    }
    {
        let r = &mut s.hyprcut_record;
        if r.phase == Phase::ChapterDone && r.chapter + 1 < r.script.chapters.len() {
            r.chapter += 1;
            r.line = r.first_open(r.chapter);
        }
        if let Some(l) = u64_p(p, "line") {
            r.line = (l as usize).saturating_sub(1);
        }
        let n = r.chapter_lines().len();
        if n == 0 {
            return Err(bad("record.start", "this chapter has no lines"));
        }
        if r.line >= n {
            r.line = 0;
        }
    }
    begin_reading(s)?;
    s.hyprcut_record.redo = None;
    state(s, p)
}

/// Opens the mic and the writer and counts in on the chosen line.
fn begin_reading(s: &mut Session) -> Result<()> {
    if s.hyprcut_record.phase != Phase::MicTest {
        open_input(s)?;
    } else {
        input(s).discard();
    }
    let rescue = s.persistence.as_ref().map(|p| p.data_dir.clone()).or_else(|| crate::autosave::data_dir_override().map(Path::to_path_buf));
    let r = &mut s.hyprcut_record;
    if r.writer.is_none() {
        r.rescue = rescue.map(|d| d.join("rescued-takes"));
        let (tx, rx) = spawn_writer(r.rescue.clone());
        r.writer = Some(tx);
        r.written = Some(rx);
    }
    r.last_bad = None;
    r.round = 1;
    r.cue = Cue::Read;
    r.countin_left = (COUNT_IN_S * f64::from(r.rate)) as usize;
    r.room.clear();
    r.phase = Phase::CountIn;
    r.message.clear();
    r.error.clear();
    Ok(())
}

fn begin_take(r: &mut Recorder) {
    r.buf.clear();
    r.take_peak = 0.0;
    r.endpoint = Some(Endpoint::new(r.rate, r.threshold_db));
    r.phase = Phase::Take;
}

/// Reads what the input captured and moves the session on: count-in, takes, the end of a reading.
fn pump(s: &mut Session, p: &Value) -> Result<Value> {
    follow_film(s);
    poll_workers(s);
    if s.hyprcut_record.phase == Phase::Listen {
        pump_listen(&mut s.hyprcut_record, u64_p(p, "frames"));
        return state(s, p);
    }
    if !s.hyprcut_record.live() {
        return state(s, p);
    }
    let rate = s.hyprcut_record.rate;
    let frames = u64_p(p, "frames").map_or(rate as usize, |f| f as usize);
    let channel = s.prefs.voice_over.input_channel as usize;
    let block = input(s).read(frames);
    let err = input(s).error();
    let mono: Vec<f32> = block.get(channel.min(block.len().saturating_sub(1))).cloned().unwrap_or_default();
    if let Some(e) = err {
        close_input(s);
        let r = &mut s.hyprcut_record;
        r.error = format!("the mic stopped: {e}");
        r.phase = Phase::Paused;
        return state(s, p);
    }
    let r = &mut s.hyprcut_record;
    r.level = mono.iter().fold(0f32, |m, x| m.max(x.abs()));
    match r.phase {
        Phase::CountIn => {
            r.room.extend_from_slice(&mono);
            r.countin_left = r.countin_left.saturating_sub(mono.len());
            if r.countin_left == 0 {
                r.threshold_db = threshold_from_room(&r.room, r.rate);
                begin_take(r);
            }
        }
        Phase::Take => {
            r.take_peak = r.take_peak.max(r.level);
            r.buf.extend_from_slice(&mono);
            let ended = r.endpoint.as_mut().is_some_and(|e| e.feed(&mono));
            let (elapsed, heard) = r.endpoint.as_ref().map_or((0.0, false), |e| (e.elapsed(), e.heard()));
            let words = r.line_text(r.line).map_or(0, |l| words(l).len()) as f64;
            let too_long = elapsed > words / WORDS_PER_S * 3.0 + 10.0;
            if ended || heard && too_long {
                finish_take(s);
                if !s.hyprcut_record.live() {
                    close_input(s);
                }
            } else if !heard && elapsed > NO_VOICE_PAUSE_S {
                r.phase = Phase::Paused;
                r.message = "paused: no voice for 20 s · space goes on".into();
                r.buf.clear();
            }
        }
        _ => {}
    }
    state(s, p)
}

fn poll_workers(s: &mut Session) {
    let mut into_film = IntoFilm::Nothing;
    let r = &mut s.hyprcut_record;
    if let Some(rx) = &r.loading
        && let Ok(res) = rx.try_recv()
    {
        r.loading = None;
        match res {
            Ok(mut l) => {
                into_film = std::mem::take(&mut l.into_film);
                r.missing = false;
                r.intro = false;
                r.script = l.script;
                r.script_path = l.script_path;
                r.candidates = l.candidates;
                r.takes = l.takes;
                r.chapter = (0..r.script.chapters.len()).find(|&c| r.first_open(c) < r.script.chapters[c].lines.len()).unwrap_or(0);
                r.line = r.first_open(r.chapter).min(r.chapter_lines().len().saturating_sub(1));
                r.phase = Phase::Ready;
                r.message = l.note;
            }
            Err(e) => {
                r.phase = Phase::Empty;
                r.missing = e.missing;
                if e.missing {
                    r.error.clear();
                    r.message = e.msg;
                } else {
                    r.error = e.msg;
                    r.message.clear();
                }
            }
        }
    }
    if let Some(rx) = &r.folder
        && let Ok(res) = rx.try_recv()
    {
        r.folder = None;
        match res {
            Ok(d) => r.folder_ready = Some(d),
            Err(e) => r.error = format!("the script folder: {e}"),
        }
    }
    let answers: Vec<Written> = r.written.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    for answer in answers {
        on_written(r, answer);
    }
    into_the_film(s, into_film);
}

/// A script file the page read becomes the film's script item: a film without one adopts
/// the script in its folder, a file the person brought in replaces it. One undo step; the next
/// save writes it back into `script/`.
fn into_the_film(s: &mut Session, into: IntoFilm) {
    let (text, name, only_if_none) = match into {
        IntoFilm::Nothing => return,
        IntoFilm::IfNone { text, name } => (text, name, true),
        IntoFilm::Replace { text, name } => (text, name, false),
    };
    if only_if_none && crate::hyprcut_script::film_script(s).is_some() {
        return;
    }
    if let Err(e) = s.execute(crate::hyprcut_script::REPLACE, json!({"text": text, "name": name})) {
        s.hyprcut_record.error = format!("the script could not join the film: {e}");
    }
}

/// The reading ended: trim, check, write, and move to the next reading.
fn finish_take(s: &mut Session) {
    let r = &mut s.hyprcut_record;
    let Some(ep) = r.endpoint.take() else { return };
    let rate = f64::from(r.rate);
    let text = r.line_text(r.line).unwrap_or("").to_string();
    let (a, b) = (ep.first_voice.unwrap_or(0.0), ep.last_voice.unwrap_or(ep.elapsed()));
    let from = ((a - PAD_BEFORE_S).max(0.0) * rate) as usize;
    let to = (((b + PAD_AFTER_S) * rate) as usize).min(r.buf.len());
    let kept: Vec<f32> = r.buf.get(from.min(to)..to).map(<[f32]>::to_vec).unwrap_or_default();
    let verdict = check_take(&kept, r.rate, &text, Some((a - from as f64 / rate, b - from as f64 / rate)), ep.voice_seconds());
    let take = r.next_take_number(r.chapter, r.line);
    let seconds = kept.len() as f64 / rate;
    let name = format!("ch{:02}-l{:03}-t{take}.wav", r.chapter + 1, r.line + 1);
    let dir = Path::new(&r.out_dir).join(format!("ch{:02}", r.chapter + 1));
    let verdict_word = match &verdict {
        Verdict::Good => "good",
        Verdict::Clipped { .. } => "clipped",
        Verdict::Short => "short",
        Verdict::Quiet => "quiet",
    };
    let record = TakeRecord { chapter: r.chapter, line: r.line, take, text, verdict: verdict_word.into(), kept: false, file: String::new(), seconds };
    let index = r.takes.len();
    r.takes.push(record.clone());
    r.recorded_seconds += seconds;
    let job =
        WriteJob { index, path: dir.join(name), wav: crate::voiceover::write_wav_f32(&kept, r.rate), log: Path::new(&r.out_dir).join("takes.jsonl"), record };
    retry_failed(r);
    if let Some(w) = &r.writer
        && w.send(job).is_ok()
    {
        r.pending_writes += 1;
    } else {
        r.error = "the take writer stopped; the take was not saved".into();
    }
    r.buf.clear();
    if verdict.good() {
        r.last_bad = None;
        advance(r);
    } else {
        r.last_bad = Some(index);
        r.cue = Cue::Again { why: verdict.ask() };
        begin_take(r);
    }
}

/// After a good reading: the second reading of this line, else the next line, else the chapter's end.
fn advance(r: &mut Recorder) {
    if r.round == 1 {
        r.round = 2;
        r.cue = Cue::OnceMore;
        begin_take(r);
        return;
    }
    r.round = 1;
    r.cue = Cue::Read;
    if let Some(back) = r.redo.take() {
        r.message = format!("line {} read again", r.line + 1);
        r.phase = back;
        r.endpoint = None;
        if back == Phase::Ready {
            r.line = r.first_open(r.chapter).min(r.chapter_lines().len().saturating_sub(1));
        }
        return;
    }
    if r.line + 1 < r.chapter_lines().len() {
        r.line += 1;
        begin_take(r);
    } else {
        r.phase = Phase::ChapterDone;
        r.endpoint = None;
    }
}

fn need_live(s: &Session, cmd: &str) -> Result<()> {
    if matches!(s.hyprcut_record.phase, Phase::CountIn | Phase::Take | Phase::Paused) { Ok(()) } else { Err(bad(cmd, "nothing is recording")) }
}

/// R: the reading in progress is thrown away and starts again.
fn again(s: &mut Session, p: &Value) -> Result<Value> {
    need_live(s, "record.again")?;
    input(s).discard();
    let r = &mut s.hyprcut_record;
    r.cue = Cue::Again { why: "from the top of the line".into() };
    if r.phase != Phase::CountIn {
        begin_take(r);
    }
    state(s, p)
}

fn back(s: &mut Session, p: &Value) -> Result<Value> {
    need_live(s, "record.back")?;
    input(s).discard();
    let r = &mut s.hyprcut_record;
    r.last_bad = None; // K keeps only a take of the line on screen
    r.line = r.line.saturating_sub(1);
    r.round = 1;
    r.cue = Cue::Read;
    if r.phase != Phase::CountIn {
        begin_take(r);
    }
    state(s, p)
}

fn skip(s: &mut Session, p: &Value) -> Result<Value> {
    need_live(s, "record.skip")?;
    input(s).discard();
    let r = &mut s.hyprcut_record;
    r.last_bad = None; // K keeps only a take of the line on screen
    r.round = 2;
    r.buf.clear();
    advance(r);
    if !r.live() {
        close_input(s);
    }
    state(s, p)
}

/// K: keep the take the check asked again for, and go on as if it were good.
fn keep(s: &mut Session, p: &Value) -> Result<Value> {
    need_live(s, "record.keep")?;
    let r = &mut s.hyprcut_record;
    let Some(i) = r.last_bad.take() else { return Err(bad("record.keep", "no take is waiting to be kept")) };
    if let Some(job) = r.failed.iter_mut().find(|j| j.index == i) {
        // not in the box yet: its own line will say kept when it lands
        job.record.kept = true;
        if let Some(t) = r.takes.get_mut(i) {
            t.kept = true;
        }
    } else if let Some(t) = r.takes.get_mut(i) {
        t.kept = true;
        // a line of its own in takes.jsonl: the take's own line keeps the check's verdict
        let mut kept = t.clone();
        kept.verdict = "kept".into();
        let job = WriteJob { index: usize::MAX, path: PathBuf::new(), wav: Vec::new(), log: Path::new(&r.out_dir).join("takes.jsonl"), record: kept };
        if let Some(w) = &r.writer
            && w.send(job).is_ok()
        {
            r.pending_writes += 1;
        }
    }
    input(s).discard();
    let r = &mut s.hyprcut_record;
    advance(r);
    if !r.live() {
        close_input(s);
    }
    state(s, p)
}

/// Space: pause or go on. Going on starts the reading again from the top of the line.
fn pause(s: &mut Session, p: &Value) -> Result<Value> {
    match s.hyprcut_record.phase {
        Phase::Take | Phase::CountIn => {
            let r = &mut s.hyprcut_record;
            r.phase = Phase::Paused;
            r.buf.clear();
            r.endpoint = None;
            r.message = "paused · space goes on".into();
        }
        Phase::Paused => {
            if !s.hyprcut_record.error.is_empty() {
                open_input(s)?;
                s.hyprcut_record.error.clear();
            } else {
                input(s).discard();
            }
            let r = &mut s.hyprcut_record;
            r.message.clear();
            begin_take(r);
        }
        _ => return Err(bad("record.pause", "nothing is recording")),
    }
    state(s, p)
}

/// Esc: the reading in progress is thrown away, the mic closes, the start card shows.
fn stop(s: &mut Session, p: &Value) -> Result<Value> {
    if !s.hyprcut_record.live() {
        return state(s, p);
    }
    close_input(s);
    let r = &mut s.hyprcut_record;
    r.phase = Phase::Ready;
    r.buf.clear();
    r.endpoint = None;
    r.level = 0.0;
    r.round = 1;
    r.cue = Cue::Read;
    r.redo = None;
    retry_failed(r);
    r.message = if r.pending_writes > 0 || !r.failed.is_empty() {
        "stopped · finished takes are still being written".into()
    } else {
        "stopped · every finished take is saved".into()
    };
    state(s, p)
}

/// T: the meter runs and nothing is kept, until T or Esc.
fn mic_test(s: &mut Session, p: &Value) -> Result<Value> {
    match s.hyprcut_record.phase {
        Phase::MicTest => return stop(s, p),
        Phase::Ready | Phase::ChapterDone => {}
        _ => return Err(bad("record.test", "stop recording first")),
    }
    open_input(s)?;
    let r = &mut s.hyprcut_record;
    r.phase = Phase::MicTest;
    r.take_peak = 0.0;
    r.message = "mic test · speak as loud as you will read · T ends it".into();
    state(s, p)
}

/// The take [`chosen`] for each line of `chapter` among those on the drive, in line order: the
/// same take `record.place` lays down.
fn good_takes_in_order(r: &Recorder, chapter: usize) -> Vec<ListenTake> {
    let n = r.script.chapters.get(chapter).map_or(0, |c| c.lines.len());
    (0..n)
        .filter_map(|line| {
            let t = chosen(r.takes.iter().filter(|t| t.chapter == chapter && t.line == line && !t.file.is_empty()))?;
            Some(ListenTake { line, take: t.take, text: t.text.clone(), file: t.file.clone(), start: 0, len: 0 })
        })
        .collect()
}

/// L: play the chapter's good takes, last good take per line, in line order. While listening,
/// `line` jumps to that line's take.
fn listen(s: &mut Session, p: &Value) -> Result<Value> {
    let r = &mut s.hyprcut_record;
    let line = u64_p(p, "line").map(|l| (l as usize).saturating_sub(1));
    if r.phase == Phase::Listen {
        if let Some(l) = line {
            let i = r.listen.takes.iter().position(|t| t.line >= l).unwrap_or(r.listen.takes.len().saturating_sub(1));
            r.listen.jump(i);
        }
        return state(s, p);
    }
    if !matches!(r.phase, Phase::Ready | Phase::ChapterDone) {
        return Err(bad("record.listen", "stop recording first"));
    }
    if r.pending_writes > 0 {
        return Err(bad("record.listen", "the last takes are still being saved; one moment"));
    }
    let takes = good_takes_in_order(r, r.chapter);
    if takes.is_empty() {
        return Err(bad("record.listen", format!("chapter {} has no good takes yet", r.chapter + 1)));
    }
    let from = line.map_or(0, |l| takes.iter().position(|t| t.line >= l).unwrap_or(0));
    let files: Vec<String> = takes.iter().map(|t| t.file.clone()).collect();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("record listen".into())
        .spawn(move || {
            let _ = tx.send(load_listen(files));
        })
        .map_err(|e| bad("record.listen", e.to_string()))?;
    r.listen = Listen { chapter: r.chapter, takes, audio: None, loading: Some(rx), back_to: r.phase, from, last: None };
    r.phase = Phase::Listen;
    r.message.clear();
    r.error.clear();
    state(s, p)
}

/// Stop listening: back to the card it came from.
fn listen_stop(s: &mut Session, p: &Value) -> Result<Value> {
    let r = &mut s.hyprcut_record;
    if r.phase == Phase::Listen {
        r.phase = r.listen.back_to;
        r.listen = Listen::default();
        r.message.clear();
    }
    state(s, p)
}

/// The listening moves on: the audio comes in, `at` follows the clock while no output plays it,
/// and the end goes back to the card.
fn pump_listen(r: &mut Recorder, frames: Option<u64>) {
    if let Some(rx) = &r.listen.loading
        && let Ok(res) = rx.try_recv()
    {
        r.listen.loading = None;
        match res {
            Ok((samples, spans)) => {
                for (t, (start, len)) in r.listen.takes.iter_mut().zip(spans) {
                    t.start = start;
                    t.len = len;
                }
                r.listen.audio = Some(Arc::new(ListenAudio { rate: RATE, samples, at: AtomicU64::new(0), heard: AtomicBool::new(false) }));
                let from = r.listen.from;
                r.listen.jump(from);
            }
            Err(e) => {
                r.phase = r.listen.back_to;
                r.listen = Listen::default();
                r.error = format!("could not play the takes back: {e}");
                return;
            }
        }
    }
    let Some(a) = r.listen.audio.clone() else { return };
    let now = web_time::Instant::now();
    let step = match frames {
        Some(f) => f,
        None => r.listen.last.map_or(0, |t| (now.duration_since(t).as_secs_f64().min(0.5) * f64::from(a.rate)) as u64),
    };
    r.listen.last = Some(now);
    if !a.heard.load(Ordering::Relaxed) {
        a.at.fetch_add(step, Ordering::Relaxed);
    }
    if a.at.load(Ordering::Relaxed) >= r.listen.total() {
        r.phase = r.listen.back_to;
        r.message = format!("listened to chapter {}", r.listen.chapter + 1);
        r.listen = Listen::default();
    }
}

/// Read one line of the chapter twice again (from a card), then back to that card.
fn redo(s: &mut Session, p: &Value) -> Result<Value> {
    let back = s.hyprcut_record.phase;
    if !matches!(back, Phase::Ready | Phase::ChapterDone) {
        return Err(bad("record.redo", "stop recording or listening first"));
    }
    let n = s.hyprcut_record.chapter_lines().len();
    let line = u64_p(p, "line").ok_or_else(|| bad("record.redo", "line is 1-based"))? as usize;
    if line == 0 || line > n {
        return Err(bad("record.redo", format!("chapter {} has {n} lines", s.hyprcut_record.chapter + 1)));
    }
    s.hyprcut_record.line = line - 1;
    begin_reading(s)?;
    s.hyprcut_record.redo = Some(back);
    state(s, p)
}

fn spec(id: &'static str, label: &'static str, params: &'static str, run: fn(&mut Session, &Value) -> Result<Value>, journal: bool) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: crate::commands::always, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub fn commands() -> Vec<CommandSpec> {
    vec![
        spec("record.page", "Record Page", r#"{"open":bool?}"#, page, false),
        spec("record.open", "Load the Script to Record", r#"{"script":path?,"box":dir?}"#, open_script, true),
        spec("record.chapter", "Pick the Chapter to Record", r#"{"n":n}"#, pick_chapter, false),
        spec("record.start", "Start Recording the Chapter", r#"{"line":n?}"#, start, true),
        spec("record.pump", "Record: Read the Input", r#"{"frames":n?}"#, pump, false),
        spec("record.again", "Record: Read the Line Again", "{}", again, false),
        spec("record.back", "Record: Back a Line", "{}", back, false),
        spec("record.skip", "Record: Skip the Line", "{}", skip, false),
        spec("record.keep", "Record: Keep This Take", "{}", keep, false),
        spec("record.pause", "Record: Pause or Go On", "{}", pause, false),
        spec("record.stop", "Record: Stop and Save", "{}", stop, true),
        spec("record.test", "Record: Mic Test", "{}", mic_test, false),
        spec("record.listen", "Record: Listen to the Chapter", r#"{"line":n?}"#, listen, false),
        spec("record.listenStop", "Record: Stop Listening", "{}", listen_stop, false),
        spec("record.redo", "Record: Read One Line Again", r#"{"line":n}"#, redo, true),
        spec("record.state", "Record: State", "{}", state, false),
        spec("record.import", "Record: Bring In a Script File", r#"{"path":path,"box":dir?}"#, import_script, true),
        spec("record.paste", "Record: Paste the Script", r#"{"text":string,"box":dir?}"#, paste_script, true),
        spec("record.folder", "Record: Open the Script Folder", r#"{"box":dir?}"#, script_folder, false),
        spec("record.intro", "Record: What This Page Is For", r#"{"open":bool?}"#, intro, false),
    ]
}

/// Chapters whose every line has two good takes.
pub fn done_chapters(r: &Recorder) -> BTreeSet<usize> {
    (0..r.script.chapters.len()).filter(|&c| r.first_open(c) >= r.script.chapters[c].lines.len()).collect()
}

#[cfg(test)]
#[path = "hyprcut_record_tests.rs"]
mod tests;
