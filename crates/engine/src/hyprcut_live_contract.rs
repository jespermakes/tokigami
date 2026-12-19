//! The land contract, version 1 (`docs/hyprcut/agent-land-contract-2026-12-18.md`): what a rough
//! cut run writes (`status.jsonl` lines and `land/<chapter>[.draft].json` files), read into a
//! [`Board`] that says where each chapter sits on the run's sequence and how far the run is.
//! Pure: no drive, no session; the watcher reads the files, [`crate::hyprcut_live`] lands them.

use std::collections::BTreeMap;

use serde_json::Value;

/// The contract version this reader knows.
pub const VERSION: u64 = 1;

/// One chapter as the run announced it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Planned {
    pub key: String,
    pub title: String,
    /// Seconds roughcut expects before a cut exists: the slot an unlanded chapter holds.
    pub planned: f64,
}

/// One `status.jsonl` line.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Run { t: f64, title: String, chapters: Vec<Planned>, stages: Vec<String>, after: Vec<String> },
    Stage { t: f64, chapter: Option<String>, stage: String, start: bool, note: Option<String> },
    Draft { t: f64, chapter: String, file: String },
    Final { t: f64, chapter: String, file: String },
    Error { t: f64, chapter: Option<String>, stage: Option<String>, message: String, fatal: bool },
    Done { t: f64, ok: bool, message: Option<String> },
}

impl Event {
    pub fn t(&self) -> f64 {
        match self {
            Event::Run { t, .. }
            | Event::Stage { t, .. }
            | Event::Draft { t, .. }
            | Event::Final { t, .. }
            | Event::Error { t, .. }
            | Event::Done { t, .. } => *t,
        }
    }
}

/// Why a line or file was not read.
#[derive(Clone, Debug, PartialEq)]
pub enum Unread {
    /// Not JSON, or a key missing or of the wrong kind: the words say which.
    Bad(String),
    /// A version this reader does not know.
    Newer(u64),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unread::Bad(why) => f.write_str(why),
            Unread::Newer(v) => write!(f, "the rough cut speaks contract version {v}; this Tokigami reads {VERSION}: update Tokigami"),
        }
    }
}

fn version(v: &Value) -> Result<(), Unread> {
    match v.get("v").and_then(Value::as_u64) {
        Some(VERSION) => Ok(()),
        Some(n) if n > VERSION => Err(Unread::Newer(n)),
        _ => Err(Unread::Bad("no \"v\": 1".into())),
    }
}

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str, Unread> {
    v.get(k).and_then(Value::as_str).ok_or_else(|| Unread::Bad(format!("no \"{k}\"")))
}

fn opt_s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn num(v: &Value, k: &str) -> Result<f64, Unread> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).ok_or_else(|| Unread::Bad(format!("no number \"{k}\"")))
}

/// RFC 3339 to Unix seconds.
pub fn unix(t: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(t).ok().map(|d| d.timestamp_millis() as f64 / 1000.0)
}

fn names(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// Reads one `status.jsonl` line (a parsed object).
pub fn event(v: &Value) -> Result<Event, Unread> {
    version(v)?;
    let t = unix(s(v, "t")?).ok_or_else(|| Unread::Bad("\"t\" is not an RFC 3339 time".into()))?;
    Ok(match s(v, "event")? {
        "run" => {
            let chapters = v
                .get("chapters")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
                .ok_or_else(|| Unread::Bad("a run line needs \"chapters\"".into()))?
                .iter()
                .map(|c| {
                    let key = s(c, "key")?.to_string();
                    Ok(Planned { title: opt_s(c, "title").unwrap_or_else(|| key.clone()), planned: num(c, "planned").unwrap_or(0.0).max(0.0), key })
                })
                .collect::<Result<Vec<_>, Unread>>()?;
            Event::Run {
                t,
                title: opt_s(v, "title").or_else(|| opt_s(v, "film")).unwrap_or_default(),
                chapters,
                stages: names(v, "stages"),
                after: names(v, "after"),
            }
        }
        "stage" => Event::Stage {
            t,
            chapter: opt_s(v, "chapter"),
            stage: s(v, "stage")?.to_string(),
            start: match s(v, "state")? {
                "start" => true,
                "end" => false,
                other => return Err(Unread::Bad(format!("stage state \"{other}\" is not start or end"))),
            },
            note: opt_s(v, "note"),
        },
        "draft" => Event::Draft { t, chapter: s(v, "chapter")?.to_string(), file: s(v, "file")?.to_string() },
        "final" => Event::Final { t, chapter: s(v, "chapter")?.to_string(), file: s(v, "file")?.to_string() },
        "error" => Event::Error {
            t,
            chapter: opt_s(v, "chapter"),
            stage: opt_s(v, "stage"),
            message: s(v, "message")?.to_string(),
            fatal: v.get("fatal").and_then(Value::as_bool).unwrap_or(false),
        },
        "done" => Event::Done { t, ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false), message: opt_s(v, "message") },
        other => return Err(Unread::Bad(format!("unknown event \"{other}\""))),
    })
}

/// One placed clip of a land file, chapter-local seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: String,
    pub video: bool,
    pub track: usize,
    pub tin: f64,
    pub tout: f64,
    pub file: String,
    pub src: f64,
    pub label: Option<String>,
    pub link: Option<String>,
}

/// A stretch left empty, with what belongs there.
#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    pub tin: f64,
    pub text: String,
}

/// A marker, chapter-local.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: f64,
    pub name: String,
    pub comment: String,
}

/// One `land/<chapter>[.draft].json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Land {
    pub chapter: String,
    pub draft: bool,
    pub duration: f64,
    pub clips: Vec<Clip>,
    pub gaps: Vec<Gap>,
    pub marks: Vec<Mark>,
}

/// The highest track number a land file may name.
pub const MAX_TRACK: usize = 9;

/// Reads a land file (a parsed object).
pub fn land(v: &Value) -> Result<Land, Unread> {
    version(v)?;
    let duration = num(v, "duration")?;
    if duration <= 0.0 {
        return Err(Unread::Bad("\"duration\" must be more than 0".into()));
    }
    let clips = v
        .get("clips")
        .and_then(Value::as_array)
        .ok_or_else(|| Unread::Bad("no \"clips\"".into()))?
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let track = s(c, "track")?;
            let (video, index) = match track.split_at_checked(1) {
                Some(("V", i)) => (true, i),
                Some(("A", i)) => (false, i),
                _ => return Err(Unread::Bad(format!("clip {n}: track \"{track}\" is not V1..V9 or A1..A9"))),
            };
            let track = index
                .parse::<usize>()
                .ok()
                .filter(|i| (1..=MAX_TRACK).contains(i))
                .ok_or_else(|| Unread::Bad(format!("clip {n}: track number 1 to {MAX_TRACK}")))?;
            let (tin, tout, src) = (num(c, "in")?, num(c, "out")?, num(c, "src")?);
            if tin < 0.0 || tout <= tin || src < 0.0 {
                return Err(Unread::Bad(format!("clip {n}: needs 0 <= in < out and src >= 0")));
            }
            let file = s(c, "file")?.to_string();
            if !file.starts_with('/') {
                return Err(Unread::Bad(format!("clip {n}: \"file\" must be an absolute path")));
            }
            Ok(Clip {
                id: opt_s(c, "id").unwrap_or_else(|| format!("#{n}")),
                video,
                track,
                tin,
                tout,
                file,
                src,
                label: opt_s(c, "label"),
                link: opt_s(c, "link"),
            })
        })
        .collect::<Result<Vec<_>, Unread>>()?;
    let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let gaps = list("gaps").iter().filter_map(|g| Some(Gap { tin: num(g, "in").ok()?, text: opt_s(g, "text").unwrap_or_default() })).collect();
    let marks = list("markers")
        .iter()
        .filter_map(|m| Some(Mark { at: num(m, "at").ok()?, name: opt_s(m, "name").unwrap_or_default(), comment: opt_s(m, "comment").unwrap_or_default() }))
        .collect();
    Ok(Land { chapter: s(v, "chapter")?.to_string(), draft: v.get("draft").and_then(Value::as_bool).unwrap_or(false), duration, clips, gaps, marks })
}

/// Where a chapter stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chapter {
    pub planned: Planned,
    /// The stage it is in now, with when it began; None between stages and before the first.
    pub stage: Option<(String, f64)>,
    /// When it entered its first stage.
    pub started: Option<f64>,
    /// What landed last: its length, whether a draft, when.
    pub landed: Option<(f64, bool, f64)>,
    /// When its final landed.
    pub finished: Option<f64>,
    /// The last error that named it.
    pub error: Option<String>,
}

/// A run as the status lines tell it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub title: String,
    pub started: f64,
    pub chapters: Vec<Chapter>,
    pub stages: Vec<String>,
    pub after: Vec<String>,
    /// A whole-film stage in hand (the film pass), with when it began.
    pub film_stage: Option<(String, f64)>,
    /// The last thing that happened, in words.
    pub line: String,
    /// The last error, and whether it stopped the run.
    pub error: Option<(String, bool)>,
    /// When it ended, and whether well.
    pub done: Option<(f64, bool)>,
    /// The newest time any line carried.
    pub last: f64,
}

impl Board {
    pub fn index(&self, key: &str) -> Option<usize> {
        self.chapters.iter().position(|c| c.planned.key == key)
    }

    fn title_of(&self, key: &str) -> String {
        self.index(key).map(|i| self.chapters[i].planned.title.clone()).unwrap_or_else(|| key.to_string())
    }

    /// Applies one line. A `run` line starts the board over. A line for a chapter the run did not
    /// announce is an error on the board, not a panic.
    pub fn apply(&mut self, e: &Event) {
        self.last = self.last.max(e.t());
        match e {
            Event::Run { t, title, chapters, stages, after } => {
                *self = Board {
                    title: title.clone(),
                    started: *t,
                    chapters: chapters.iter().map(|p| Chapter { planned: p.clone(), ..Chapter::default() }).collect(),
                    stages: stages.clone(),
                    after: after.clone(),
                    line: "the run has started".into(),
                    last: *t,
                    ..Board::default()
                };
            }
            Event::Stage { t, chapter: None, stage, start, note } => {
                self.film_stage = start.then(|| (stage.clone(), *t));
                // a film-wide stage named "film" reads as the film's own pass, not "film: film"
                let stage = if stage == "film" { "a last look" } else { stage.as_str() };
                self.line = stage_line("the whole film", stage, *start, note.as_deref());
            }
            Event::Stage { t, chapter: Some(key), stage, start, note } => match self.index(key) {
                Some(i) => {
                    let c = &mut self.chapters[i];
                    c.started.get_or_insert(*t);
                    c.stage = start.then(|| (stage.clone(), *t));
                    let title = c.planned.title.clone();
                    self.line = stage_line(&title, stage, *start, note.as_deref());
                }
                None => self.error = Some((format!("a stage for chapter {key}, which the run did not announce"), false)),
            },
            Event::Draft { .. } | Event::Final { .. } => {} // a landing, see [`Board::landed`]
            Event::Error { chapter, stage, message, fatal, .. } => {
                let at = match (chapter, stage) {
                    (Some(c), _) => format!("{}: {message}", self.title_of(c)),
                    (None, Some(st)) => format!("{st}: {message}"),
                    (None, None) => message.clone(),
                };
                if let Some(i) = chapter.as_deref().and_then(|c| self.index(c)) {
                    self.chapters[i].error = Some(message.clone());
                }
                self.error = Some((at, *fatal));
            }
            Event::Done { t, ok, message } => {
                self.done = Some((*t, *ok));
                self.film_stage = None;
                for c in &mut self.chapters {
                    c.stage = None;
                }
                self.line = message.clone().unwrap_or_else(|| if *ok { "the rough cut is done".into() } else { "the run stopped".into() });
            }
        }
    }

    /// A chapter landed: `duration` seconds, a draft or its final, at `t`.
    pub fn landed(&mut self, key: &str, duration: f64, draft: bool, t: f64, clips: usize) {
        self.last = self.last.max(t);
        if let Some(i) = self.index(key) {
            let c = &mut self.chapters[i];
            c.started.get_or_insert(t);
            c.landed = Some((duration, draft, t));
            if draft {
                c.finished = None;
            } else {
                c.finished = Some(t);
                c.stage = None;
            }
            let title = c.planned.title.clone();
            self.line = if draft { format!("{title}: the draft is on the timeline, {clips} clips") } else { format!("{title}: final, {clips} clips") };
        }
    }

    /// Each chapter's slot on the run's sequence, in film order: (start, length) in seconds. A
    /// chapter takes its landed length, or its planned length until it lands.
    pub fn slots(&self) -> Vec<(f64, f64)> {
        let mut at = 0.0;
        self.chapters
            .iter()
            .map(|c| {
                let len = c.landed.map_or(c.planned.planned, |l| l.0);
                let slot = (at, len);
                at += len;
                slot
            })
            .collect()
    }

    /// Chapters final, and drafts on the timeline.
    pub fn counts(&self) -> (usize, usize) {
        let finals = self.chapters.iter().filter(|c| c.finished.is_some()).count();
        let drafts = self.chapters.iter().filter(|c| c.landed.is_some_and(|l| l.1)).count();
        (finals, drafts)
    }

    /// About how long is left at `now`, as a range in seconds (low, high), from how long the
    /// final chapters took (first stage to final). None before a chapter is final, and once the
    /// run is done. Chapters may run side by side: the ones under way finish somewhere between the
    /// fastest and the slowest so far, minus what they have run; the ones not started yet follow
    /// in waves as wide as the ones under way. A film pass after the chapters is not counted (the
    /// strip says so).
    pub fn time_left(&self, now: f64) -> Option<(f64, f64)> {
        if self.done.is_some() {
            return None;
        }
        let took: Vec<f64> = self.chapters.iter().filter_map(|c| Some(c.finished? - c.started?)).map(|d| d.max(0.0)).collect();
        let (fast, slow) = (took.iter().copied().fold(f64::INFINITY, f64::min), took.iter().copied().fold(0.0_f64, f64::max));
        if !fast.is_finite() {
            return None;
        }
        let open: Vec<&Chapter> = self.chapters.iter().filter(|c| c.finished.is_none()).collect();
        if open.is_empty() {
            return Some((0.0, 0.0));
        }
        let under_way: Vec<f64> = open.iter().filter_map(|c| c.started).map(|s| (now - s).max(0.0)).collect();
        let queued = open.len() - under_way.len();
        let lo_now = under_way.iter().map(|r| (fast - r).max(0.0)).fold(0.0, f64::max);
        let hi_now = under_way.iter().map(|r| (slow - r).max(0.0)).fold(0.0, f64::max);
        let width = under_way.len().max(1);
        let waves = queued.div_ceil(width) as f64;
        let lo = if under_way.is_empty() { fast } else { lo_now + waves * fast };
        let hi = hi_now + waves * slow;
        Some((lo, hi.max(lo)))
    }

    /// A short name for the run's state.
    pub fn ended(&self) -> bool {
        self.done.is_some() || self.error.as_ref().is_some_and(|e| e.1)
    }
}

fn stage_line(what: &str, stage: &str, start: bool, note: Option<&str>) -> String {
    let base = if start { format!("{what}: {stage}") } else { format!("{what}: {stage} done") };
    match note {
        Some(n) if !n.trim().is_empty() => format!("{base} ({n})"),
        _ => base,
    }
}

/// The lines of a `status.jsonl` text, read into events. Lines that do not read are returned
/// with their line number and why, so the strip can say so; the rest go on.
pub fn read_lines(text: &str) -> (Vec<Event>, Vec<(usize, Unread)>) {
    let mut events = Vec::new();
    let mut bad = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        match serde_json::from_str::<Value>(line).map_err(|e| Unread::Bad(e.to_string())).and_then(|v| event(&v)) {
            Ok(e) => events.push(e),
            Err(why) => bad.push((n + 1, why)),
        }
    }
    (events, bad)
}

/// The land files a set of events names, by their path relative to the film room.
pub fn land_files(events: &[Event]) -> BTreeMap<String, (String, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Draft { chapter, file, .. } => Some((file.clone(), (chapter.clone(), true))),
            Event::Final { chapter, file, .. } => Some((file.clone(), (chapter.clone(), false))),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "hyprcut_live_contract_tests.rs"]
mod tests;
