//! The cut sheet (Jesper Makes fork, lane AF-2, 18 Dec 2026): the open sequence as text an agent
//! can read in a few thousand tokens and cut by editing.
//!
//! | command | changes | what it does |
//! |---|---|---|
//! | `hyprcut.sheet {}` | no | `{"sheet": text, "clips": n, "markers": n, "stamp": s}` for the active sequence |
//! | `hyprcut.sheet.apply {"sheet", "dryRun"?, "force"?}` | one undo step | turns an edited sheet into ordinary commands (`timeline.delete`, `timeline.trim`, `timeline.move`, `timeline.slip`, `clip.rename`, `markers.*`) and runs them as one step |
//! | `hyprcut.sheet.edit {"edits", "dryRun"?}` | one undo step | edits named by line anchor (`c281#7f3a start 42.0`), see [`edit`] |
//! | `hyprcut.sheet.footage {}` | no | the media files no clip plays, keyed on from the cut sheet's keys, see [`footage`] |
//! | `hyprcut.sheet.diff {"from", "to"?, "full"?}` | no | what changed between two sequences or two sheet texts, see [`diff`] |
//! | `hyprcut.sheet.note {"note"?, "window"?, "maxLines"?, "maxBytes"?}` | no | the sheet around one note, bounded, see [`note_view`] |
//!
//! Under a clip line, reading lines (`  # ...`, skipped by apply): what the clip says, and its
//! alternative takes (`  # takes 2 ...: now "why"`, `  # alt 1: f3 @12.500 len 2.000 "why"`, AG-13).
//!
//! One line per clip: its anchor, track, timeline in and out, source in, source file, label, all in
//! seconds; the text after `#` repeats them as timecode and is for reading only. Source files are
//! listed once (`f1 "/path"`) and the clips name them by key. Markers follow, one line each.
//!
//! The anchor (lane AF-8) is the clip's id and a four-letter tag made from what the line says, in
//! ticks: `c281#7f3a`, markers `m12#09be`. The tag stays the same across save and reopen and
//! changes when anything on the line changes, so an edit that names an anchor can tell whether the
//! line it was written against is still the line in the film.
//!
//! Apply compares the edited sheet with the sheet of the film as it stands now: only what changed
//! becomes a command, so an unchanged sheet changes nothing and makes no undo step. The `stamp`
//! line names the state the sheet was made from; apply refuses a sheet made from another state
//! unless `force` is set, so a stale sheet never undoes newer edits. A clip or marker goes only
//! when its line is marked for it with a leading `-` (`-c281 ...`, `-m7 ...`): a line that is
//! simply missing is refused with the ids it left out, and nothing changes, so a cut-off or
//! half-pasted sheet never deletes the rest of the film. After the commands ran,
//! apply checks that every clip stands where its line says; when a neighbour, the end of the
//! media or a linked partner got in the way, everything is taken back and the error says which
//! line. A dry run, a refused sheet and an unchanged one leave the open sequence as it was: the
//! sheet's sequence is opened only when its edit lands. Nothing reads or writes a drive: the
//! sheet is built from the project in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use filmcraft_project::{ClipId, ItemKind, MediaRef, Sequence, TrackId, TrackKind};
use filmcraft_time::{FrameRate, Tick, format_timecode_frames};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, has_seq, str_p};
use crate::hyprcut_marker_ripple::BLUR_MARKER;
use crate::{EngineError, Result, Session};

const SHEET: &str = "hyprcut.sheet";
const APPLY: &str = "hyprcut.sheet.apply";
/// The format version on the `sheet` line. Version 2 adds the line anchors; a version 1 sheet (no
/// tags) still applies.
const VERSION: u32 = 2;
/// What a dry run returns through `edit_group` to have it roll everything back.
const DRY_RUN: &str = "\u{0}hyprcut.sheet dry run\u{0}";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: SHEET,
            label: "Cut Sheet",
            menu: &[],
            shortcut: None,
            params: r#"{"timecode":"timeline"|"all"|"none"?,"words":bool=true (what each clip says, under its line)}"#,
            enabled: has_seq,
            run: sheet_cmd,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
        CommandSpec {
            id: APPLY,
            label: "Apply Cut Sheet",
            menu: &[],
            shortcut: None,
            params: r#"{"sheet":str,"dryRun":bool?,"force":bool?,"blurMarkers":bool? (may change or delete a BLUR NOT CONVERTED marker)}"#,
            enabled: has_seq,
            run: apply_cmd,
            journal: true,
            named: crate::commands::NamedKeys::NONE,
        },
        edit::spec(),
        footage::spec(),
        diff::spec(),
        note_view::spec(),
    ]
}

fn sheet_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let text = render_with(s, Timecode::from_param(p)?, bool_p(p, "words").unwrap_or(true)).map_err(|e| bad(SHEET, e))?;
    let parsed = parse(&text).map_err(|e| bad(SHEET, e))?;
    Ok(json!({"sheet": text, "clips": parsed.clips.len(), "markers": parsed.markers.len(), "stamp": parsed.stamp}))
}

fn apply_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let text = str_p(p, "sheet").ok_or_else(|| bad(APPLY, "need `sheet`: the edited text of a cut sheet"))?;
    let blur_ok = bool_p(p, "blurMarkers").unwrap_or(false);
    apply(s, text, bool_p(p, "dryRun").unwrap_or(false), bool_p(p, "force").unwrap_or(false), blur_ok)
}

#[path = "hyprcut_sheet_diff.rs"]
pub mod diff;
#[path = "hyprcut_sheet_edit.rs"]
pub mod edit;
#[path = "hyprcut_sheet_footage.rs"]
pub mod footage;
#[path = "hyprcut_sheet_note_view.rs"]
pub mod note_view;
#[path = "hyprcut_sheet_verbs.rs"]
mod verbs;

// ---- writing the sheet ----

/// Seconds as the sheet writes them. Two numbers are the same on the sheet when they print the same.
fn secs(t: Tick) -> String {
    fmt3(t.seconds())
}

fn fmt3(v: f64) -> String {
    let s = format!("{v:.3}");
    if s == "-0.000" { "0.000".into() } else { s }
}

fn track_name(kind: TrackKind, index: usize) -> String {
    format!("{}{}", if kind == TrackKind::Video { "V" } else { "A" }, index + 1)
}

/// What a clip plays, as its file line says it.
fn source_of(s: &Session, item: filmcraft_project::ItemId) -> String {
    let Some(it) = s.project.item(item) else { return "missing item".into() };
    match &it.kind {
        ItemKind::Media(m) => match &m.media {
            MediaRef::File { path } => path.clone(),
            MediaRef::Generator(_) => format!("generator: {}", it.name),
        },
        ItemKind::Sequence(_) => format!("sequence: {}", it.name),
        ItemKind::Script(_) => format!("script: {}", it.name),
        ItemKind::Subclip { .. } => format!("subclip: {}", it.name),
        ItemKind::AdjustmentLayer { .. } => format!("adjustment layer: {}", it.name),
        ItemKind::Graphic { .. } => format!("graphic: {}", it.name),
    }
}

fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// FNV-1a, 64 bit.
fn fnv(body: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in body.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Names the state of the film a sheet was made from.
fn stamp_of(body: &str) -> String {
    format!("{:016x}", fnv(body))
}

/// The tag of one line's anchor: four hex letters folded from the hash of what the line holds.
fn tag_of(content: &str) -> String {
    let h = fnv(content);
    format!("{:04x}", (h ^ (h >> 16) ^ (h >> 32) ^ (h >> 48)) & 0xffff)
}

/// A clip line's tag: everything the line says, in ticks (the timecode is the same numbers again).
fn clip_tag(track: &str, file: &str, it: &filmcraft_project::TrackItem) -> String {
    tag_of(&format!(
        "{track} {} {} {} {file} {} {} {:?} {} {} {}",
        it.start.0,
        it.end().0,
        it.source_in.0,
        quote(&it.name),
        it.enabled,
        it.link,
        it.speed,
        it.reverse,
        it.frame_hold.is_some()
    ))
}

/// A marker line's tag: its time, length, name and comment, in ticks.
pub(crate) fn marker_tag(m: &filmcraft_project::Marker) -> String {
    tag_of(&format!("{} {} {} {}", m.start.0, m.duration.0, quote(&m.name), quote(&m.comment)))
}

/// The clips standing at `t` on the active sequence, as the sheet names them: anchor, track and
/// label (`c281#398c V1 "drone"`), video tracks first, the top track first. Used by playhead notes.
pub(crate) fn clips_at(s: &Session, q: &Sequence, t: Tick) -> Vec<String> {
    let mut out = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let mut order: Vec<_> = q.tracks(kind).iter().enumerate().collect();
        if kind == TrackKind::Video {
            order.reverse();
        }
        for (i, tr) in order {
            let track = track_name(kind, i);
            for it in tr.items.iter().filter(|it| it.start <= t && t < it.end()) {
                let file = source_of(s, it.item);
                out.push(format!("c{}#{} {track} {}", it.id.0, clip_tag(&track, &file, it), quote(&it.name)));
            }
        }
    }
    out
}

/// How much timecode the sheet repeats after `#`: the timeline in and out (the default), also each
/// clip's source in, or none (the leanest sheet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timecode {
    #[default]
    Timeline,
    All,
    None,
}

impl Timecode {
    fn from_param(p: &Value) -> Result<Self> {
        match str_p(p, "timecode") {
            None | Some("timeline") => Ok(Self::Timeline),
            Some("all") => Ok(Self::All),
            Some("none") => Ok(Self::None),
            Some(other) => Err(bad(SHEET, format!("`timecode` is timeline, all or none, not {other}"))),
        }
    }
}

/// The label a clip line leaves out: the file's own name.
fn default_label(file: &str) -> &str {
    let file = if file.starts_with('/') { file } else { file.split_once(": ").map_or(file, |(_, rest)| rest) };
    file.rsplit('/').next().unwrap_or(file)
}

/// The folder every file path shares, when there are several: written once as `root`.
fn common_root(files: &[String]) -> Option<String> {
    let paths: Vec<&str> = files.iter().map(String::as_str).filter(|f| f.starts_with('/')).collect();
    if paths.len() < 2 {
        return None;
    }
    let first = *paths.first()?;
    // the longest folder (ending in `/`) that starts every path
    let mut root = first.get(..first.rfind('/')? + 1)?;
    while !paths.iter().all(|p| p.starts_with(root)) {
        let shorter = root.get(..root.len().checked_sub(1)?)?;
        root = shorter.get(..shorter.rfind('/')? + 1)?;
    }
    (root.len() > 1).then(|| root.to_string())
}

/// Every file a sheet key can name, in key order (`f1` first): the files the clips of `q` play, in
/// the order the cut sheet lists them, each with the item its first clip plays; with `footage`,
/// then every other media file of the film, by item id (the footage sheet's keys, AG-08).
pub(crate) fn file_dictionary(s: &Session, q: &Sequence, footage: bool) -> Vec<(String, filmcraft_project::ItemId)> {
    let mut out: Vec<(String, filmcraft_project::ItemId)> = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        for t in q.tracks(kind) {
            for it in &t.items {
                let file = source_of(s, it.item);
                if !out.iter().any(|(f, _)| *f == file) {
                    out.push((file, it.item));
                }
            }
        }
    }
    if footage {
        let mut rest: Vec<(String, filmcraft_project::ItemId)> = s
            .project
            .items
            .values()
            .filter_map(|it| match &it.kind {
                ItemKind::Media(m) => match &m.media {
                    MediaRef::File { path } => Some((path.clone(), it.id)),
                    MediaRef::Generator(_) => None,
                },
                _ => None,
            })
            .collect();
        rest.sort_by_key(|(_, id)| id.0);
        for (f, id) in rest {
            if !out.iter().any(|(g, _)| *g == f) {
                out.push((f, id));
            }
        }
    }
    out
}

/// The sheet of the active sequence.
pub fn render(s: &Session, timecode: Timecode) -> std::result::Result<String, String> {
    render_with(s, timecode, false)
}

/// What each clip says, by clip id: its transcript words heard through it, in order (AG-08).
fn spoken(s: &Session) -> BTreeMap<u64, String> {
    let mut out: BTreeMap<u64, String> = BTreeMap::new();
    for w in crate::transcript::sequence_words(s) {
        let line = out.entry(w.clip.0).or_default();
        for part in w.text.split_whitespace() {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(part);
        }
    }
    out
}

/// The sheet of the active sequence; with `words`, each clip that has speech gets a reading line
/// under it (`  # says: ...`), which apply skips like every `#` text.
pub fn render_with(s: &Session, timecode: Timecode, words: bool) -> std::result::Result<String, String> {
    let seq_id = s.state.active_sequence.ok_or("no sequence is open")?;
    render_of(s, seq_id, timecode, words)
}

/// The sheet of sequence `seq_id`, open or not (the diff reads two). `words` reads the transcript
/// through the active sequence, so it is honoured only for the active one.
pub fn render_of(s: &Session, seq_id: filmcraft_project::ItemId, timecode: Timecode, words: bool) -> std::result::Result<String, String> {
    let q = s.project.sequence(seq_id).ok_or_else(|| format!("there is no sequence {} in this film", seq_id.0))?;
    let words = words && s.state.active_sequence == Some(seq_id);
    let rate = q.settings.frame_rate;
    let df = q.settings.drop_frame && rate.supports_drop_frame();
    let tc = |t: Tick| format_timecode_frames(rate.frame_at(t), rate, df);
    let offset = rate.tick_of(q.start_timecode);
    let says = if words { spoken(s) } else { BTreeMap::new() };

    let files: Vec<String> = file_dictionary(s, q, false).into_iter().map(|(f, _)| f).collect();
    // what the stamp is made of: every value in ticks, so any change at all shows
    let mut canon = format!("{}\n", seq_id.0);
    let mut clips = String::new();
    let mut n_clips = 0usize;
    // the cut sheet's keys and then the footage's, made only when a clip has takes (AG-13)
    let mut all_files: Option<Vec<(String, filmcraft_project::ItemId)>> = None;
    for kind in [TrackKind::Video, TrackKind::Audio] {
        for (i, t) in q.tracks(kind).iter().enumerate() {
            let track = track_name(kind, i);
            for it in &t.items {
                let file = source_of(s, it.item);
                let key = files.iter().position(|f| *f == file).map_or(0, |k| k + 1);
                let tag = clip_tag(&track, &file, it);
                // the tag folds in enabled, link, speed, reverse and hold, so the stamp sees them too (RE-09)
                let _ = writeln!(canon, "c{} {track} {} {} {} {file} {} {tag}", it.id.0, it.start.0, it.end().0, it.source_in.0, quote(&it.name));
                let label = if it.name == default_label(&file) { String::new() } else { format!(" {}", quote(&it.name)) };
                let mut note = String::new();
                match timecode {
                    Timecode::None => {}
                    Timecode::Timeline => {
                        let _ = write!(note, " {}-{}", tc(it.start + offset), tc(it.end() + offset));
                    }
                    Timecode::All => {
                        let _ = write!(note, " {}-{} @{}", tc(it.start + offset), tc(it.end() + offset), tc(it.source_in));
                    }
                }
                if !it.enabled {
                    note.push_str(" off");
                }
                if let Some(l) = it.link {
                    let _ = write!(note, " link {l}");
                }
                if (it.speed - 1.0).abs() > f64::EPSILON {
                    let _ = write!(note, " speed {}", it.speed);
                }
                if it.reverse {
                    note.push_str(" reverse");
                }
                if it.frame_hold.is_some() {
                    note.push_str(" hold");
                }
                let _ = write!(
                    clips,
                    "{:<11} {:<3} {:>8} {:>8} {:>8} {:<3}{label}",
                    format!("c{}#{tag}", it.id.0),
                    track,
                    secs(it.start),
                    secs(it.end()),
                    secs(it.source_in),
                    format!("f{key}")
                );
                if note.is_empty() {
                    clips.push('\n');
                } else {
                    let _ = writeln!(clips, "  #{note}");
                }
                if let Some(said) = says.get(&it.id.0) {
                    let _ = writeln!(clips, "  # says: {said}");
                }
                if let Some(a) = crate::hyprcut_alt_takes::alts_of(it) {
                    let dict = all_files.get_or_insert_with(|| file_dictionary(s, q, true));
                    alt_lines(&mut clips, s, &a, dict, files.len());
                }
                n_clips += 1;
            }
        }
    }
    let mut markers: Vec<&filmcraft_project::Marker> = q.markers.iter().collect();
    markers.sort_by_key(|m| (m.start, m.id.0));
    let mut marker_lines = String::new();
    for m in &markers {
        let _ = writeln!(canon, "m{} {} {} {} {}", m.id.0, m.start.0, m.duration.0, quote(&m.name), quote(&m.comment));
        let tag = marker_tag(m);
        let _ =
            write!(marker_lines, "{:<11} {:>8} {:>6} {} {}", format!("m{}#{tag}", m.id.0), secs(m.start), secs(m.duration), quote(&m.name), quote(&m.comment));
        if timecode == Timecode::None {
            marker_lines.push('\n');
        } else {
            let _ = writeln!(marker_lines, "  # {}", tc(m.start + offset));
        }
    }
    let root = common_root(&files);
    let mut file_lines = String::new();
    for (k, f) in files.iter().enumerate() {
        let shown = match root.as_deref().and_then(|r| f.strip_prefix(r)) {
            Some(rest) => format!("./{rest}"),
            None => f.clone(),
        };
        let _ = writeln!(file_lines, "f{:<3} {}", k + 1, quote(&shown));
    }
    let name = s.project.item(seq_id).map(|i| i.name.clone()).unwrap_or_default();

    let transitions: usize = q.all_tracks().map(|t| t.transitions.len()).sum();
    let captions: usize = q.caption_tracks.iter().map(|t| t.captions.len()).sum();
    let mut out = String::new();
    let _ = writeln!(out, "# Tokigami cut sheet. Seconds are the truth; the text after # is for reading only.");
    let _ = writeln!(out, "# Change in/out to move or trim a clip, its track to move it there, src to slip it, the label");
    let _ = writeln!(out, "# (left out when it is the file's name) to rename it. Put - before a line's id to delete it");
    let _ = writeln!(out, "# (-c281, -m7); a missing line is refused. A marker line with id m+ adds a marker. Keep the");
    let _ = writeln!(out, "# stamp: apply refuses a sheet made from another state of the film. Or edit by anchor, with no");
    let _ = writeln!(out, "# line retyped: `c281#7f3a start 42.0` (keys in out start src track label delete; markers");
    let _ = writeln!(out, "# at dur name comment delete; m+ at 3.0 name \"x\" adds). A stale tag is refused with the line now.");
    let _ = writeln!(out, "# Two edges: a line whose in and out both change keeping its length is a move (src stays); one");
    let _ = writeln!(out, "# that changes its length is two trims, and the in trim moves src with it (a head trim). To move");
    let _ = writeln!(out, "# and change the length, edit by anchor with start (a move) and out. Verbs, by anchor: ripple c281#7f3a,");
    let _ = writeln!(out, "# split c281#7f3a at 12.5, enable/disable c281#7f3a, speed c281#7f3a 2.0 (ripple), insert f3 10 14 at 42.0 (track V2).");
    let _ = writeln!(out, "sheet {VERSION}");
    let _ = writeln!(
        out,
        "sequence {} {}  # {} fps{}, starts {}, {n_clips} clips, {} markers, {transitions} transitions, {captions} captions (not listed)",
        seq_id.0,
        quote(&name),
        rate.label(),
        if df { " drop frame" } else { "" },
        tc(offset),
        markers.len()
    );
    let _ = writeln!(out, "stamp {}", stamp_of(&canon));
    if let Some(r) = &root {
        let _ = writeln!(out, "root {}", quote(r));
    }
    out.push_str(&crate::hyprcut_notes::sheet_block(&s.project.notes)); // Hyprcut fork: story notes, read only here
    let _ = writeln!(out, "# files (./ is under root)");
    out.push_str(&file_lines);
    let _ = writeln!(out, "# clips: id track in out src file label");
    out.push_str(&clips);
    let _ = writeln!(out, "# markers: id at duration name comment");
    out.push_str(&marker_lines);
    out.push_str(&crate::hyprcut_note::sheet_block(s, q, timecode != Timecode::None)); // Hyprcut fork: playhead notes, read only here
    Ok(out)
}

/// A clip's alternative takes as reading lines under its line (AG-13): why the take standing now is
/// there, then each take by file key, source in, the length the agent liked and why. A take of a
/// file the cut sheet does not list keeps its footage sheet key and says the file's name.
fn alt_lines(out: &mut String, s: &Session, a: &crate::hyprcut_alt_takes::Alts, dict: &[(String, filmcraft_project::ItemId)], on_sheet: usize) {
    let _ = writeln!(out, "  # takes {} (hyprcut.alt.swap or Alt+T swaps in alt 1): now {}", a.takes.len(), quote(&a.why));
    for (i, t) in a.takes.iter().enumerate() {
        let file = source_of(s, t.item);
        let file = match dict.iter().position(|(f, _)| *f == file) {
            Some(k) if k < on_sheet => format!("f{}", k + 1),
            Some(k) => format!("f{} {}", k + 1, quote(default_label(&file))),
            None => quote(&file),
        };
        let len = t.len.map(|l| format!(" len {}", secs(l))).unwrap_or_default();
        let _ = writeln!(out, "  # alt {}: {file} @{}{len} {}", i + 1, secs(t.source_in), quote(&t.why));
    }
}

// ---- reading a sheet ----

#[derive(Clone, Debug, PartialEq)]
struct ClipRow {
    line: usize,
    id: u64,
    /// The anchor's tag, when the line has one.
    tag: Option<String>,
    track: String,
    tin: f64,
    tout: f64,
    src: f64,
    file: String,
    /// As the line gives it; `None` = the file's own name ([`Sheet::label`]).
    label: Option<String>,
    /// An anchored edit said `start`: a change of both edges is a move, whatever the length (AG-03).
    moved: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct MarkerRow {
    line: usize,
    /// `None` for a new marker (`m+`).
    id: Option<u64>,
    /// The anchor's tag, when the line has one.
    tag: Option<String>,
    at: f64,
    dur: f64,
    name: String,
    comment: String,
}

#[derive(Clone, Debug, Default)]
struct Sheet {
    seq: Option<u64>,
    stamp: Option<String>,
    /// The folder `./` file lines are under.
    root: Option<String>,
    /// File key to what the clip plays, `./` already resolved against `root`.
    files: BTreeMap<String, String>,
    clips: Vec<ClipRow>,
    markers: Vec<MarkerRow>,
    /// Clip lines marked for deletion (`-c<id>`), as (line, id).
    delete_clips: Vec<(usize, u64)>,
    /// Marker lines marked for deletion (`-m<id>`), as (line, id).
    delete_markers: Vec<(usize, u64)>,
    /// Made from anchored edits, not a retyped sheet: errors name the edit, not the line.
    from_edits: bool,
    /// The call passed `"blurMarkers": true`: it may change or delete a privacy marker (RE-06).
    blur_ok: bool,
}

impl Sheet {
    /// Where an error points: the sheet line, or for anchored edits the edit's number.
    fn place(&self, line: usize) -> String {
        match (self.from_edits, line) {
            (false, n) => format!("line {n}"),
            (true, 0) => "a line no edit named".into(),
            (true, n) => format!("edit {n}"),
        }
    }
}

/// A line's first word split into the id part and the anchor's tag: `c281#7f3a` is (`c281`, `7f3a`).
fn split_anchor(head: &str) -> (&str, Option<String>) {
    match head.split_once('#') {
        Some((id, tag)) => (id, Some(tag.to_ascii_lowercase())),
        None => (head, None),
    }
}

/// The words of one line: bare words, and JSON strings decoded. A `#` outside a string ends it.
fn words(line: &str) -> std::result::Result<Vec<String>, String> {
    let mut out = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b.get(i).copied() {
            Some(c) if c.is_ascii_whitespace() => i += 1,
            Some(b'#') => break,
            Some(b'"') => {
                let mut j = i + 1;
                let mut escaped = false;
                loop {
                    match b.get(j).copied() {
                        None => return Err("a quoted text has no closing \"".into()),
                        Some(b'\\') if !escaped => escaped = true,
                        Some(b'"') if !escaped => break,
                        Some(_) => escaped = false,
                    }
                    j += 1;
                }
                let raw = line.get(i..=j).ok_or("a quoted text is cut off")?;
                out.push(serde_json::from_str::<String>(raw).map_err(|e| format!("quoted text {raw}: {e}"))?);
                i = j + 1;
            }
            Some(_) => {
                let start = i;
                while b.get(i).is_some_and(|c| !c.is_ascii_whitespace()) {
                    i += 1;
                }
                out.push(line.get(start..i).unwrap_or_default().to_string());
            }
            None => break,
        }
    }
    Ok(out)
}

fn num(w: &[String], i: usize, what: &str) -> std::result::Result<f64, String> {
    let raw = w.get(i).ok_or_else(|| format!("missing {what}"))?;
    let v: f64 = raw.parse().map_err(|_| format!("{what} `{raw}` is not a number of seconds"))?;
    if !v.is_finite() || v.abs() > 1.0e7 {
        return Err(format!("{what} `{raw}` is out of range"));
    }
    Ok(v)
}

fn text(w: &[String], i: usize, what: &str) -> std::result::Result<String, String> {
    w.get(i).cloned().ok_or_else(|| format!("missing {what}"))
}

fn parse(src: &str) -> std::result::Result<Sheet, String> {
    let mut sh = Sheet::default();
    for (n, line) in src.lines().enumerate() {
        let n = n + 1;
        let at = |e: String| format!("line {n}: {e}");
        let w = words(line).map_err(at)?;
        let Some(word) = w.first() else { continue };
        let (head, tag) = split_anchor(word);
        let head = head.to_string();
        match head.as_str() {
            "sheet" => {
                let v: u32 = w.get(1).and_then(|v| v.parse().ok()).ok_or_else(|| at("`sheet` needs its version".into()))?;
                if !(1..=VERSION).contains(&v) {
                    return Err(at(format!("this is a version {v} sheet; this build reads versions 1 to {VERSION}")));
                }
            }
            "sequence" => sh.seq = Some(w.get(1).and_then(|v| v.parse().ok()).ok_or_else(|| at("`sequence` needs the sequence id".into()))?),
            "stamp" => sh.stamp = w.get(1).cloned(),
            "root" => sh.root = Some(text(&w, 1, "the root folder").map_err(at)?),
            h if h.starts_with('f') && h.len() > 1 && h[1..].bytes().all(|c| c.is_ascii_digit()) => {
                let f = text(&w, 1, "the file").map_err(at)?;
                if sh.files.insert(h.to_string(), f).is_some() {
                    return Err(at(format!("file {h} is listed twice")));
                }
            }
            h if h.starts_with("-c") || h.starts_with("-m") => {
                let id: u64 = h[2..].parse().map_err(|_| at(format!("`{h}` is not a clip or marker to delete (-c or -m and a number)")))?;
                if h.starts_with("-c") { sh.delete_clips.push((n, id)) } else { sh.delete_markers.push((n, id)) }
            }
            h if h.starts_with('c') && h.len() > 1 => {
                let id: u64 = h[1..].parse().map_err(|_| at(format!("`{h}` is not a clip id (c and a number)")))?;
                let row = ClipRow {
                    line: n,
                    id,
                    tag,
                    track: text(&w, 1, "the track").map_err(at)?,
                    tin: num(&w, 2, "in").map_err(at)?,
                    tout: num(&w, 3, "out").map_err(at)?,
                    src: num(&w, 4, "src").map_err(at)?,
                    file: text(&w, 5, "the file key").map_err(at)?,
                    label: w.get(6).cloned(),
                    moved: false,
                };
                if w.len() > 7 {
                    return Err(at(format!("a clip line has at most 7 fields; this one has {} (quote a label with spaces)", w.len())));
                }
                sh.clips.push(row);
            }
            h if h.starts_with('m') && h.len() > 1 => {
                let id = if h == "m+" { None } else { Some(h[1..].parse().map_err(|_| at(format!("`{h}` is not a marker id (m and a number, or m+)")))?) };
                // RE-09: a line cut short is an error, never an empty name or comment; only a new
                // marker (`m+`) may leave out its comment
                let dur = num(&w, 2, "duration").map_err(at)?;
                let row = MarkerRow {
                    line: n,
                    id,
                    tag,
                    at: num(&w, 1, "at").map_err(at)?,
                    dur,
                    name: text(&w, 3, "the name (a marker line is id at duration \"name\" \"comment\")").map_err(at)?,
                    comment: match id {
                        None => w.get(4).cloned().unwrap_or_default(),
                        Some(_) => text(&w, 4, "the comment (a marker line is id at duration \"name\" \"comment\"; write \"\" for none)").map_err(at)?,
                    },
                };
                if w.len() > 5 {
                    return Err(at(format!("a marker line has at most 5 fields; this one has {} (quote names with spaces)", w.len())));
                }
                sh.markers.push(row);
            }
            other => return Err(at(format!("unknown line `{other}`: lines start with sheet, sequence, stamp, root, f<n>, c<id>, m<id>, -c<id> or -m<id>"))),
        }
    }
    for (key, f) in &mut sh.files {
        if let Some(rest) = f.strip_prefix("./") {
            let root = sh.root.as_deref().ok_or_else(|| format!("file {key} is under root, but the sheet has no root line"))?;
            *f = format!("{root}{rest}");
        }
    }
    Ok(sh)
}

impl Sheet {
    /// The label of a clip line: as written, else the name of its file.
    fn label(&self, row: &ClipRow) -> String {
        row.label.clone().unwrap_or_else(|| self.files.get(&row.file).map(|f| default_label(f).to_string()).unwrap_or_default())
    }
}

// ---- applying an edited sheet ----

/// What one clip's line asks for, in ticks.
struct Target {
    line: usize,
    id: ClipId,
    track: TrackId,
    tin: Tick,
    tout: Tick,
    /// Only when the line's src changed.
    src: Option<Tick>,
    in_changed: bool,
    out_changed: bool,
    track_changed: bool,
    /// Both edges change and it is a move (same length, or `start`), not two trims (AG-03).
    moves: bool,
    label: Option<String>,
}

fn frame_tick(rate: FrameRate, seconds: f64) -> Tick {
    rate.tick_of((seconds * rate.as_f64()).round() as i64)
}

fn track_by_name(q: &Sequence, name: &str) -> Option<(TrackKind, TrackId)> {
    let mut chars = name.chars();
    let kind = match chars.next()? {
        'V' | 'v' => TrackKind::Video,
        'A' | 'a' => TrackKind::Audio,
        _ => return None,
    };
    let i: usize = chars.as_str().parse().ok()?;
    q.tracks(kind).get(i.checked_sub(1)?).map(|t| (kind, t.id))
}

fn step(id: &str, params: Value) -> Value {
    json!({"id": id, "params": params})
}

/// Run one command of the plan; its error names the line it came from.
fn run(s: &mut Session, done: &mut Vec<Value>, why: &str, cmd: &str, params: Value) -> Result<()> {
    s.execute(cmd, params.clone()).map_err(|e| EngineError::Other(format!("{why}: {cmd}: {e}")))?;
    done.push(step(cmd, params));
    Ok(())
}

fn clip_now(s: &Session, id: ClipId) -> Option<(TrackId, Tick, Tick, Tick)> {
    let q = s.active_sequence()?;
    let (t, it) = q.find_item(id)?;
    Some((t, it.start, it.end(), it.source_in))
}

/// The ids in `ids` as a short list for an error: the first twenty, then how many more.
fn id_list(prefix: char, ids: &[u64]) -> String {
    let mut out: Vec<String> = ids.iter().take(20).map(|id| format!("{prefix}{id}")).collect();
    if ids.len() > 20 {
        out.push(format!("and {} more", ids.len() - 20));
    }
    out.join(", ")
}

/// Apply an edited sheet to the active sequence (see the module docs). When the sheet is of
/// another sequence, that one is opened for the apply and stays open only when the edit landed.
pub fn apply(s: &mut Session, src: &str, dry_run: bool, force: bool, blur_ok: bool) -> Result<Value> {
    let mut edited = parse(src).map_err(|e| bad(APPLY, e))?;
    edited.blur_ok = blur_ok;
    let Some(seq) = edited.seq.filter(|seq| s.state.active_sequence.map(|i| i.0) != Some(*seq)) else {
        return apply_here(s, edited, dry_run, force, VIA_APPLY);
    };
    if s.project.sequence(filmcraft_project::ItemId(seq)).is_none() {
        return Err(bad(APPLY, format!("the sheet is of sequence {seq}, which is not in this film")));
    }
    let (active, open, selection, events) = (s.state.active_sequence, s.state.open_sequences.clone(), s.state.selection.clone(), s.events.len());
    s.execute("sequence.open", json!({"item": seq}))?;
    let r = apply_here(s, edited, dry_run, force, VIA_APPLY);
    let landed = r.as_ref().is_ok_and(|v| !dry_run && v["applied"].as_u64().is_some_and(|n| n > 0));
    if !landed {
        // his timeline stays on the sequence he had open, as if the sheet had not been tried
        s.state.active_sequence = active;
        s.state.open_sequences = open;
        s.state.selection = selection;
        let opened = filmcraft_project::ItemId(seq);
        let mut i = 0;
        s.events.retain(|e| {
            i += 1;
            i <= events || !matches!(e, crate::Event::OpenSequence(id) if *id == opened)
        });
    }
    r
}

/// How an apply names itself: the command its errors name and the label of its undo step.
#[derive(Clone, Copy)]
struct Via {
    cmd: &'static str,
    label: &'static str,
    /// Said after an error where a clip did not land: how to write it so it does.
    hint: &'static str,
}

const VIA_APPLY: Via = Via { cmd: APPLY, label: "Apply Cut Sheet", hint: "" };

fn apply_here(s: &mut Session, edited: Sheet, dry_run: bool, force: bool, via: Via) -> Result<Value> {
    let cmd = via.cmd;
    let now_text = render(s, Timecode::None).map_err(|e| bad(cmd, e))?;
    let now = parse(&now_text).map_err(|e| bad(cmd, format!("the film's own sheet: {e}")))?;
    if !force && edited.stamp != now.stamp {
        return Err(bad(
            APPLY,
            format!(
                "the film changed since this sheet was made (sheet stamp {}, film now {}): make a new sheet, or pass force to apply it anyway",
                edited.stamp.as_deref().unwrap_or("missing"),
                now.stamp.as_deref().unwrap_or("?")
            ),
        ));
    }
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let rate = q.settings.frame_rate;
    let line_err = |line: usize, msg: String| bad(cmd, format!("{}: {msg}", edited.place(line)));

    // ---- clips ----
    let now_clips: BTreeMap<u64, &ClipRow> = now.clips.iter().map(|c| (c.id, c)).collect();
    let mut seen = BTreeSet::new();
    let mut targets: Vec<Target> = Vec::new();
    for row in &edited.clips {
        if !seen.insert(row.id) {
            return Err(line_err(row.line, format!("clip c{} is listed twice", row.id)));
        }
        let was = now_clips
            .get(&row.id)
            .ok_or_else(|| line_err(row.line, format!("clip c{} is not in the film (add clips with place or timeline.place)", row.id)))?;
        let file = edited.files.get(&row.file).ok_or_else(|| line_err(row.line, format!("file {} is not in the sheet's file list", row.file)))?;
        let was_file = now.files.get(&was.file).map(String::as_str).unwrap_or_default();
        if file != was_file {
            return Err(line_err(row.line, format!("c{} plays {was_file}; the sheet cannot swap a clip's source yet (use clip.replaceFromBin)", row.id)));
        }
        let (kind, track) = track_by_name(q, &row.track).ok_or_else(|| line_err(row.line, format!("no track {} in this sequence", row.track)))?;
        let (was_track, it) = q.find_item(ClipId(row.id)).ok_or_else(|| line_err(row.line, format!("clip c{} is not in the film", row.id)))?;
        if q.track(was_track).map(|t| t.kind) != Some(kind) {
            return Err(line_err(row.line, format!("c{} cannot go to {}: picture stays on V tracks, sound on A tracks", row.id, row.track)));
        }
        let in_changed = fmt3(row.tin) != fmt3(was.tin);
        let out_changed = fmt3(row.tout) != fmt3(was.tout);
        let src_changed = fmt3(row.src) != fmt3(was.src);
        let track_changed = track != was_track;
        let (label_now, label_was) = (edited.label(row), now.label(was));
        let label = (label_now != label_was).then_some(label_now);
        if !(in_changed || out_changed || src_changed || track_changed || label.is_some()) {
            continue;
        }
        let tin = if in_changed { frame_tick(rate, row.tin) } else { it.start };
        let mut tout = if out_changed { frame_tick(rate, row.tout) } else { it.end() };
        // a move that keeps the length (within half a frame) keeps it to the tick
        let same_length = ((row.tout - row.tin) - it.duration.seconds()).abs() * rate.as_f64() < 0.5;
        if in_changed && out_changed && same_length {
            tout = tin + it.duration;
        }
        // two edges: a move when the length stays or the edit said `start`; else a head and a tail trim
        let moves = in_changed && out_changed && (same_length || row.moved);
        if tin < Tick::ZERO {
            return Err(line_err(row.line, format!("c{} would start before the sequence does", row.id)));
        }
        if tout <= tin {
            return Err(line_err(row.line, format!("c{} would end before it starts (in {}, out {})", row.id, secs(tin), secs(tout))));
        }
        let src = src_changed.then(|| Tick::from_seconds_f64(row.src));
        if src.is_some_and(|t| t < Tick::ZERO) {
            return Err(line_err(row.line, format!("c{} cannot start before its media does", row.id)));
        }
        targets.push(Target { line: row.line, id: ClipId(row.id), track, tin, tout, src, in_changed, out_changed, track_changed, moves, label });
    }
    let mut deleted: Vec<u64> = Vec::new();
    for &(line, id) in &edited.delete_clips {
        if !now_clips.contains_key(&id) {
            return Err(line_err(line, format!("clip c{id} is not in the film, so it cannot be deleted")));
        }
        if !seen.insert(id) {
            return Err(line_err(line, format!("clip c{id} is listed twice (a line to keep it and one to delete it)")));
        }
        deleted.push(id);
    }
    let missing: Vec<u64> = now.clips.iter().filter(|c| !seen.contains(&c.id)).map(|c| c.id).collect();
    if !missing.is_empty() {
        return Err(bad(
            APPLY,
            format!(
                "the sheet leaves out {} clip line(s): {}. Nothing was changed. To delete a clip, keep its line and put - before its id (-c{})",
                missing.len(),
                id_list('c', &missing),
                missing.first().copied().unwrap_or_default()
            ),
        ));
    }

    // ---- markers ----
    let now_markers: BTreeMap<u64, &MarkerRow> = now.markers.iter().filter_map(|m| Some((m.id?, m))).collect();
    let mut kept_markers = BTreeSet::new();
    let mut marker_steps: Vec<(usize, &'static str, Value)> = Vec::new();
    for row in &edited.markers {
        if row.dur < 0.0 {
            return Err(line_err(row.line, format!("a marker's duration cannot be less than zero ({})", fmt3(row.dur))));
        }
        let dur_frames = (row.dur * rate.as_f64()).round() as i64;
        match row.id {
            None => {
                let mut p = json!({"time": frame_tick(rate, row.at).0, "name": row.name, "comment": row.comment});
                if dur_frames > 0 {
                    p["durationFrames"] = json!(dur_frames);
                }
                marker_steps.push((row.line, "markers.add", p));
            }
            Some(id) => {
                if !kept_markers.insert(id) {
                    return Err(line_err(row.line, format!("marker m{id} is listed twice")));
                }
                let was = now_markers.get(&id).ok_or_else(|| line_err(row.line, format!("marker m{id} is not in the film (write m+ to add one)")))?;
                let mut p = json!({"marker": id});
                let blur_changed = fmt3(row.at) != fmt3(was.at) || fmt3(row.dur) != fmt3(was.dur) || row.name != was.name || row.comment != was.comment;
                if blur_changed && !edited.blur_ok && was.name.starts_with(BLUR_MARKER) {
                    return Err(line_err(row.line, blur_refusal(id)));
                }
                if fmt3(row.at) != fmt3(was.at) {
                    p["time"] = json!(frame_tick(rate, row.at).0);
                }
                if fmt3(row.dur) != fmt3(was.dur) {
                    p["durationFrames"] = json!(dur_frames);
                }
                if row.name != was.name {
                    p["name"] = json!(row.name);
                }
                if row.comment != was.comment {
                    p["comment"] = json!(row.comment);
                }
                if p.as_object().is_some_and(|m| m.len() > 1) {
                    marker_steps.push((row.line, "markers.edit", p));
                }
            }
        }
    }
    let mut deleted_markers: Vec<u64> = Vec::new();
    for &(line, id) in &edited.delete_markers {
        if !now_markers.contains_key(&id) {
            return Err(line_err(line, format!("marker m{id} is not in the film, so it cannot be deleted")));
        }
        if !kept_markers.insert(id) {
            return Err(line_err(line, format!("marker m{id} is listed twice (a line to keep it and one to delete it)")));
        }
        if !edited.blur_ok && now_markers.get(&id).is_some_and(|m| m.name.starts_with(BLUR_MARKER)) {
            return Err(line_err(line, blur_refusal(id)));
        }
        deleted_markers.push(id);
    }
    let missing: Vec<u64> = now_markers.keys().copied().filter(|id| !kept_markers.contains(id)).collect();
    if !missing.is_empty() {
        return Err(bad(
            APPLY,
            format!(
                "the sheet leaves out {} marker line(s): {}. Nothing was changed. To delete a marker, keep its line and put - before its id (-m{})",
                missing.len(),
                id_list('m', &missing),
                missing.first().copied().unwrap_or_default()
            ),
        ));
    }

    if targets.is_empty() && deleted.is_empty() && marker_steps.is_empty() && deleted_markers.is_empty() {
        return Ok(json!({"unchanged": true, "applied": 0, "commands": [], "dryRun": dry_run}));
    }

    // What the film must look like afterwards: every clip of the sheet, each where its line says.
    let expect: Vec<(u64, usize, String)> = edited.clips.iter().map(|c| (c.id, c.line, c.track.clone())).collect();
    let before: BTreeMap<u64, (TrackId, Tick, Tick, Tick)> = expect.iter().filter_map(|(id, ..)| Some((*id, clip_now(s, ClipId(*id))?))).collect();

    let mut done: Vec<Value> = Vec::new();
    let summary = json!({
        "deleted": deleted,
        "changed": targets.iter().map(|t| t.id.0).collect::<Vec<_>>(),
        "markersDeleted": deleted_markers,
        "markerEdits": marker_steps.len(),
    });
    let place = |line: usize| edited.place(line);
    let r = s.edit_group(via.label, |s| {
        // 1. clips whose lines are marked for deletion
        if !deleted.is_empty() {
            run(s, &mut done, "-c lines", "timeline.delete", json!({"clips": deleted}))?;
        }
        let moves_needed = |t: &Target| t.track_changed || t.moves;
        // 2. trims that make a clip shorter, before anything moves into the room they free
        for t in &targets {
            let why = format!("{} (c{})", place(t.line), t.id.0);
            let Some((_, start, end, _)) = clip_now(s, t.id) else { continue };
            if moves_needed(t) {
                let shorter = (t.tout - t.tin) - (end - start);
                if shorter < Tick::ZERO {
                    run(s, &mut done, &why, "timeline.trim", trim(t.id, "out", shorter))?;
                }
                continue;
            }
            if t.in_changed && t.tin > start {
                run(s, &mut done, &why, "timeline.trim", trim(t.id, "in", t.tin - start))?;
            }
            if t.out_changed && t.tout < end {
                run(s, &mut done, &why, "timeline.trim", trim(t.id, "out", t.tout - end))?;
            }
        }
        // 3. one move for every clip that changes track or position
        let moves: Vec<Value> = targets.iter().filter(|t| moves_needed(t)).map(|t| json!({"clip": t.id.0, "track": t.track.0, "time": t.tin.0})).collect();
        if !moves.is_empty() {
            run(s, &mut done, "moved lines", "timeline.move", json!({"moves": moves, "insert": false, "linked": false}))?;
        }
        // 4. trims that make a clip longer, now that the room is there
        for t in &targets {
            let why = format!("{} (c{})", place(t.line), t.id.0);
            let Some((_, start, end, _)) = clip_now(s, t.id) else { continue };
            if t.tin < start {
                run(s, &mut done, &why, "timeline.trim", trim(t.id, "in", t.tin - start))?;
            }
            if t.tout > end {
                run(s, &mut done, &why, "timeline.trim", trim(t.id, "out", t.tout - end))?;
            }
        }
        // 5. slips, each measured from where the clip stands now (a slip carries linked partners)
        for t in &targets {
            let Some(want) = t.src else { continue };
            let Some((.., src)) = clip_now(s, t.id) else { continue };
            if secs(src) != secs(want) {
                run(s, &mut done, &format!("{} (c{})", place(t.line), t.id.0), "timeline.slip", json!({"clip": t.id.0, "delta": (want - src).0}))?;
            }
        }
        // 6. labels
        for t in &targets {
            if let Some(name) = &t.label {
                run(s, &mut done, &format!("{} (c{})", place(t.line), t.id.0), "clip.rename", json!({"clip": t.id.0, "name": name}))?;
            }
        }
        // 7. markers
        if !deleted_markers.is_empty() {
            run(s, &mut done, "-m lines", "markers.delete", json!({"markers": deleted_markers}))?;
        }
        for (line, step_cmd, p) in &marker_steps {
            run(s, &mut done, &place(*line), step_cmd, p.clone())?;
        }
        verify(s, &expect, &targets, &before, via, &place)?;
        if dry_run { Err(EngineError::Other(DRY_RUN.into())) } else { Ok(()) }
    });
    match r {
        Ok(()) => {}
        Err(EngineError::Other(m)) if m == DRY_RUN => {}
        Err(e) => return Err(e),
    }
    Ok(json!({"applied": done.len(), "commands": done, "dryRun": dry_run, "summary": summary}))
}

/// Why the sheet will not touch a privacy marker (RE-06): the export guard counts them.
fn blur_refusal(id: u64) -> String {
    format!(
        "m{id} is a privacy marker ({BLUR_MARKER}: a blur that did not convert, the export guard counts it). Nothing was changed; pass \"blurMarkers\": true only when Jesper asked for this marker to change"
    )
}

fn trim(clip: ClipId, edge: &str, delta: Tick) -> Value {
    json!({"clip": clip.0, "edge": edge, "mode": "regular", "delta": delta.0, "linked": false})
}

/// Every clip of the sheet stands where its line says, and no other clip is on the sequence.
fn verify(
    s: &Session,
    expect: &[(u64, usize, String)],
    targets: &[Target],
    before: &BTreeMap<u64, (TrackId, Tick, Tick, Tick)>,
    via: Via,
    place: &dyn Fn(usize) -> String,
) -> Result<()> {
    let (cmd, hint) = (via.cmd, via.hint);
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let wanted: BTreeSet<u64> = expect.iter().map(|e| e.0).collect();
    if let Some(extra) = q.all_tracks().flat_map(|t| t.items.iter()).find(|i| !wanted.contains(&i.id.0)) {
        return Err(bad(
            cmd,
            format!(
                "the edit took or left clip c{} that the sheet does not list (a delete takes linked partners, a move can cover a clip): nothing was changed{hint}",
                extra.id.0
            ),
        ));
    }
    for (id, line, track) in expect {
        let Some((t, start, end, src)) = clip_now(s, ClipId(*id)) else {
            return Err(bad(cmd, format!("{}: c{id} was removed by another line's edit (a delete takes linked partners): nothing was changed", place(*line))));
        };
        let now_track = track_by_name(q, track).map(|x| x.1);
        let (want_start, want_end, want_src, check_src) = match targets.iter().find(|t| t.id.0 == *id) {
            // a head trim with no src written: src moves with the in edge by as much (AG-03)
            Some(tg) if tg.src.is_none() && tg.in_changed && !tg.moves && !tg.track_changed => {
                let plain = q.find_item(ClipId(*id)).is_some_and(|(_, i)| (i.speed - 1.0).abs() < f64::EPSILON && !i.reverse);
                match before.get(id) {
                    Some(&(_, b_start, _, b_src)) if plain => (tg.tin, tg.tout, b_src + (tg.tin - b_start), true),
                    _ => (tg.tin, tg.tout, src, false),
                }
            }
            Some(tg) => (tg.tin, tg.tout, tg.src.unwrap_or(src), tg.src.is_some() || !tg.in_changed),
            None => match before.get(id) {
                Some(&(_, b_start, b_end, b_src)) => (b_start, b_end, b_src, true),
                None => continue,
            },
        };
        // a clip whose in edge moved without a src change keeps its picture: its src follows the trim
        let src_ok = !check_src
            || match targets.iter().find(|t| t.id.0 == *id) {
                Some(tg) if tg.src.is_some() => secs(src) == secs(want_src),
                Some(tg) if tg.in_changed && !tg.moves && !tg.track_changed => secs(src) == secs(want_src),
                Some(_) => src == before.get(id).map(|b| b.3).unwrap_or(src),
                None => src == want_src,
            };
        if Some(t) != now_track || start != want_start || end != want_end || !src_ok {
            // name the clip that stands where this one should go, so the fix is one look away
            let blocker = now_track
                .and_then(|nt| q.track(nt))
                .and_then(|tr| tr.items.iter().find(|i| i.id.0 != *id && i.start < want_end && i.end() > want_start))
                .map(|i| format!("; c{}#{} stands there, change it in the same go", i.id.0, clip_tag(track, &source_of(s, i.item), i)))
                .unwrap_or_default();
            return Err(bad(
                cmd,
                format!(
                    "{}: c{id} ended up at {} {}-{} src {}, not {} {}-{} src {} (a neighbour, the end of its media or a linked partner stopped it{blocker}): nothing was changed{hint}",
                    place(*line),
                    q.track(t).and_then(|tr| q.tracks(tr.kind).iter().position(|x| x.id == tr.id).map(|i| track_name(tr.kind, i))).unwrap_or_default(),
                    secs(start),
                    secs(end),
                    secs(src),
                    track,
                    secs(want_start),
                    secs(want_end),
                    secs(want_src)
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hyprcut_sheet_tests.rs"]
mod tests;
