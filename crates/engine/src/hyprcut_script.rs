// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: a script you can name, take out of the film, and cut to (Jesper Makes fork, 19 Dec 2026).
//!
//! A script written in the Script panel is a project item: the film's save keeps it, there is no
//! file of its own. These commands give it what a new user looks for: a name, a way out as plain
//! text, and its beats on the timeline to cut to.
//!
//! | command | changes the film | what it does |
//! |---|---|---|
//! | `hyprcut.script.rename {"item"?, "name"}` | one undo step | renames the script (F2 in the Script panel opens its name field) |
//! | `hyprcut.script.text {"item"?}` | no | the script as plain text, the way Import Text… reads it back |
//! | `hyprcut.script.exportText {"item"?, "path"}` | no | writes that text to a `.txt` file (in the window, on a worker) |
//! | `hyprcut.script.beats {"item"?, "by"?, "time"?, "wordsPerSecond"?, "fit"?}` | one undo step | each beat a marker on the open sequence (Ctrl+Alt+B) |
//! | `hyprcut.script.write {"name"?}` | one undo step | a new empty script (N in the Script panel) |
//! | `hyprcut.script.pick {"path"}` | one undo step | a new script from a `.txt` or `.md` file, named after it (P in the Script panel; in the window, no path asks for the file) |
//!
//! | `hyprcut.script.replace {"item"?, "text", "name"?}` | one undo step | the film's script gets new text (Record's P and Ctrl+V, the panel's Pick when a script is there) |
//!
//! `item` may be left out when the film holds one script. The window fills in the open one.
//!
//! **One script per film (Jesper, 19 Dec 2026).** The film's script item is the truth
//! ([`film_script`]): the Script panel edits it, Record reads it, every way in makes or replaces
//! it. Every save of the film in the window also writes it as `script/<name>.md` in the film's
//! folder ([`mirror_job`], [`write_mirror`], on a worker), so vocut, roughcut, agents and any text
//! editor find a plain file. Beside it a hidden stamp (`.<name>.md.tokigami`) holds a hash of what
//! was written. A file that no longer matches its stamp was edited outside Tokigami: nothing is
//! written and the window asks "use the file's version?" ([`Mirrored::OutsideEdit`]).
//!
//! **Beats.** A beat is a line with words (`"by": "line"`) or a scene: the lines from one scene
//! label (S#) to the next (`"by": "scene"`). Without `by`, scenes when the script has a scene label,
//! else lines. Each beat becomes a range marker from the playhead (or `time`) on: as long as its
//! words take to say at `wordsPerSecond` (2.5, a calm voice-over), never under one second, or all
//! of them stretched to fill `fit` seconds (`"fit": 120` for a two-minute film). The marker's name
//! is `Beat 3: …` with the beat's first words, its comment the beat's whole text. Run it again and
//! the old beat markers go first, so the timeline holds one set. Markers follow ripple edits, so
//! the beats stay with the cut.

use filmcraft_project::{ItemId, Label, Marker, MarkerId, MarkerKind, ProjectItem as Item, ScriptDocument};
use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, f64_p, has_seq, item_p, sequence_time_p, str_p};
use crate::{Result, Session};

pub const RENAME: &str = "hyprcut.script.rename";
pub const TEXT: &str = "hyprcut.script.text";
pub const EXPORT_TEXT: &str = "hyprcut.script.exportText";
pub const BEATS: &str = "hyprcut.script.beats";
/// The rename key; the Script panel answers it with its name field.
pub const RENAME_KEY: &str = "F2";
pub const BEATS_KEY: &str = "Ctrl+Alt+B";
pub const REPLACE: &str = "hyprcut.script.replace";
pub const WRITE: &str = "hyprcut.script.write";
pub const PICK: &str = "hyprcut.script.pick";
pub const MIRROR: &str = "hyprcut.script.mirror";
/// Keys that work only with the Script panel focused (`shortcuts::base_defaults` reads them): the
/// ways a script comes in, as Record's intro card has them. Elsewhere P and N stay the Pen and
/// Rolling Edit tools.
pub const PANEL_KEYS: &[(&str, &str, &str)] = &[(PICK, "P", "Script"), (WRITE, "N", "Script")];
/// The blank rows Import Text… puts above a script's first line (the panel's setup rows).
const LEADING_LINES: &str = "\n\n\n\n\n";

/// The longest script name, as `script.create` takes it.
const MAX_NAME: usize = 256;
/// A calm voice-over: 150 words a minute.
pub const WORDS_PER_SECOND: f64 = 2.5;
/// No beat is shorter on the timeline.
const MIN_BEAT_SECONDS: f64 = 1.0;
/// How many words of a beat its marker name shows.
const NAME_WORDS: usize = 8;
/// The colour of a beat marker: scripts are blue in the project.
const COLOR: Label = Label::Cerulean;
const NAME_PREFIX: &str = "Beat ";

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, shortcut, params, enabled, run, journal| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut,
        params,
        enabled,
        run,
        journal,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec(
            RENAME,
            "Rename Script",
            Some(RENAME_KEY),
            r#"{"item":id?,"name":str}  (the film's only script when no item is given; in the window, no name opens the Script panel's name field)"#,
            always,
            rename,
            false,
        ),
        spec(TEXT, "Script as Text", None, r#"{"item":id?}  (the script's lines as plain text)"#, always, text, false),
        spec(
            EXPORT_TEXT,
            "Export Script as Text…",
            None,
            r#"{"item":id?,"path":str}  (a .txt file; in the window, no path asks where)"#,
            always,
            export_text,
            false,
        ),
        spec(
            BEATS,
            "Script Beats to Timeline",
            Some(BEATS_KEY),
            r#"{"item":id?,"by":"line"|"scene"?,"time":ticks?,"seconds":f64?,"wordsPerSecond":f64?,"fit":f64?}  (range markers from the playhead; replaces earlier beat markers)"#,
            has_seq,
            beats,
            true,
        ),
        spec(
            REPLACE,
            "Replace the Script's Text",
            None,
            r#"{"item":id?,"text":str,"name":str?}  (the film's script gets this text; a new script when the film has none)"#,
            always,
            replace,
            true,
        ),
        spec(WRITE, "Write the Script", None, r#"{"name":str?}  (a new empty script; the film's script when it has one)"#, always, write, false),
        spec(
            PICK,
            "Pick a Script File…",
            None,
            r#"{"path":str?,"name":str?}  (a .txt or .md file becomes the film's script, named after the file; in the window, no path asks)"#,
            always,
            pick,
            false,
        ),
        spec(
            MIRROR,
            "Write the Script File",
            None,
            r#"{"force":bool?}  (the film's script to script/<name>.md in the film folder, as a save does; an outside edit is kept unless force)"#,
            always,
            mirror,
            false,
        ),
    ]
}

fn write(s: &mut Session, p: &Value) -> Result<Value> {
    // one script per film: Write here opens the one there is
    if let Some(it) = film_script(s) {
        return Ok(json!({"item": it.id.0, "existing": true}));
    }
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Untitled Script");
    s.execute("script.create", json!({"name": name}))
}

/// The film's script: the one the Script panel shows last (its tab view), else the first made.
pub fn film_script(s: &Session) -> Option<&Item> {
    let scripts = || s.project.items.values().filter(|it| it.as_script().is_some());
    s.state.script_tabs.active.and_then(|id| s.project.item(id)).filter(|it| it.as_script().is_some()).or_else(|| scripts().min_by_key(|it| it.id.0))
}

/// A document from plain text, as Import Text… makes it (the setup rows first).
fn document_from(text: &str) -> std::result::Result<ScriptDocument, &'static str> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n").replace('\r', "\n");
    ScriptDocument::from_text(&format!("{LEADING_LINES}{body}"))
}

fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let text = str_p(p, "text").ok_or_else(|| bad(REPLACE, "need `text`"))?;
    let item = match item_p(p, "item") {
        Some(id) => Some(script(s, p, REPLACE).map(|_| id)?),
        None => film_script(s).map(|it| it.id),
    };
    let Some(item) = item else {
        let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Untitled Script");
        return import_read(s, text, name);
    };
    let doc = document_from(text).map_err(|e| bad(REPLACE, e))?;
    let lines = doc.lines.len();
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    s.edit("Replace Script", |project, _| {
        let it = project.item_mut(item).ok_or_else(|| bad(REPLACE, "no such item"))?;
        if let Some(name) = name {
            it.name = name;
        }
        *it.as_script_mut().ok_or_else(|| bad(REPLACE, "not a script"))? = doc;
        Ok(())
    })?;
    Ok(json!({"item": item.0, "lines": lines, "replaced": true}))
}

/// What a save writes beside the film: the script as a file in the film folder's `script`.
#[derive(Clone, Debug, PartialEq)]
pub struct MirrorJob {
    pub item: u64,
    pub path: std::path::PathBuf,
    pub text: String,
}

/// The file copy of the film's script, when the film has a folder and a script with words.
pub fn mirror_job(s: &Session) -> Option<MirrorJob> {
    let it = film_script(s)?;
    let text = plain_text(it.as_script()?);
    if text.trim().is_empty() {
        return None;
    }
    let dir = crate::hyprcut_box::box_subdir(&crate::hyprcut_box::box_dir(s.path.as_deref()?)?, crate::hyprcut_box::Role::Script);
    Some(MirrorJob { item: it.id.0, path: dir.join(format!("{}.md", file_stem(&it.name))), text })
}

/// A script name as a file name: no slashes or control characters, never empty or hidden.
fn file_stem(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '-' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim().to_string();
    if clean.is_empty() { "script".into() } else { clean }
}

/// How writing the file copy went.
#[derive(Clone, Debug, PartialEq)]
pub enum Mirrored {
    Written(std::path::PathBuf),
    /// The file already holds the script.
    Same(std::path::PathBuf),
    /// The file changed since Tokigami last wrote it: nothing written, its text for the ask.
    OutsideEdit {
        path: std::path::PathBuf,
        text: String,
    },
    Failed(String),
}

/// FNV-1a: the same on every build, enough to tell whether a file is the one we wrote.
fn stamp_of(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

fn stamp_path(path: &std::path::Path) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.tokigami"))
}

/// Writes the file copy (call it off the UI thread). `force` writes over an outside edit: the
/// person chose the film's version.
pub fn write_mirror(job: &MirrorJob, force: bool) -> Mirrored {
    let stamp = stamp_path(&job.path);
    let write = || -> std::result::Result<(), String> {
        if let Some(dir) = job.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&job.path, &job.text).map_err(|e| format!("{}: {e}", job.path.display()))?;
        std::fs::write(&stamp, stamp_of(job.text.as_bytes())).map_err(|e| format!("{}: {e}", stamp.display()))
    };
    let on_disk = match std::fs::read(&job.path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return write().map_or_else(Mirrored::Failed, |()| Mirrored::Written(job.path.clone())),
        Err(e) => return Mirrored::Failed(format!("{}: {e}", job.path.display())),
    };
    if on_disk == job.text.as_bytes() {
        let _ = std::fs::write(&stamp, stamp_of(&on_disk));
        return Mirrored::Same(job.path.clone());
    }
    let ours = std::fs::read_to_string(&stamp).is_ok_and(|st| st.trim() == stamp_of(&on_disk));
    let file_text = String::from_utf8_lossy(&on_disk).into_owned();
    // a file the script was brought in from reads the same once it is a script: not an edit
    let same_words = document_from(&file_text).is_ok_and(|d| plain_text(&d) == job.text);
    if ours || same_words || force {
        return write().map_or_else(Mirrored::Failed, |()| Mirrored::Written(job.path.clone()));
    }
    Mirrored::OutsideEdit { path: job.path.clone(), text: file_text }
}

/// A script file's text and the name it gives, read anywhere (the window reads it on a worker).
pub fn read_script_file(path: &str) -> std::result::Result<(String, String), String> {
    let file = std::path::Path::new(path);
    let size = std::fs::metadata(file).map_err(|e| format!("cannot read {path}: {e}"))?.len();
    if size > ScriptDocument::MAX_TEXT_BYTES as u64 {
        return Err(format!("{path} is over the 4 MiB a script can hold"));
    }
    let bytes = std::fs::read(file).map_err(|e| format!("cannot read {path}: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
    let name = file.file_stem().and_then(std::ffi::OsStr::to_str).filter(|n| !n.is_empty()).unwrap_or("Untitled Script").to_string();
    Ok((text, name))
}

/// The new script from a file's `text`, as Import Text… makes it: the setup rows first.
pub fn import_read(s: &mut Session, text: &str, name: &str) -> Result<Value> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n").replace('\r', "\n");
    s.execute("script.importText", json!({"name": name, "text": format!("{LEADING_LINES}{body}")}))
}

fn pick(s: &mut Session, p: &Value) -> Result<Value> {
    let path =
        str_p(p, "path").map(str::trim).filter(|x| !x.is_empty()).ok_or_else(|| bad(PICK, "need `path` (the file dialog belongs to the open window)"))?;
    let (text, name) = read_script_file(path).map_err(|e| bad(PICK, e))?;
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map_or(name, str::to_string);
    take_text(s, &text, &name)
}

/// A picked or pasted text becomes the film's one script: it replaces the script there
/// is, one undo step, or makes the first.
pub fn take_text(s: &mut Session, text: &str, name: &str) -> Result<Value> {
    s.execute(REPLACE, json!({"text": text, "name": name}))
}

fn mirror(s: &mut Session, p: &Value) -> Result<Value> {
    let job = mirror_job(s).ok_or_else(|| bad(MIRROR, "no script file to write: the film needs a folder (save it) and a script with words"))?;
    let force = crate::commands::bool_p(p, "force").unwrap_or(false);
    mirrored_json(&write_mirror(&job, force)).map_err(|e| bad(MIRROR, e))
}

/// How a file copy went, as the control channel and `hyprcut.job.result` say it.
pub fn mirrored_json(m: &Mirrored) -> std::result::Result<Value, String> {
    match m {
        Mirrored::Written(path) => Ok(json!({"written": true, "path": path})),
        Mirrored::Same(path) => Ok(json!({"written": false, "same": true, "path": path})),
        Mirrored::OutsideEdit { path, .. } => Ok(json!({
            "written": false,
            "outsideEdit": true,
            "path": path,
            "ask": "the file changed outside Tokigami: run hyprcut.script.replace with its text to use it, or hyprcut.script.mirror {\"force\": true} to keep the film's"
        })),
        Mirrored::Failed(e) => Err(e.clone()),
    }
}

/// The script `p` names, or the film's only one.
fn script<'a>(s: &'a Session, p: &Value, cmd: &str) -> Result<&'a Item> {
    if let Some(id) = item_p(p, "item") {
        return s.project.item(id).filter(|it| it.as_script().is_some()).ok_or_else(|| bad(cmd, format!("item {} is not a script", id.0)));
    }
    let mut scripts = s.project.items.values().filter(|it| it.as_script().is_some());
    match (scripts.next(), scripts.next()) {
        (Some(only), None) => Ok(only),
        (None, _) => Err(bad(cmd, "this film has no script")),
        _ => Err(bad(cmd, "this film has more than one script: name it with `item`")),
    }
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let item: ItemId = script(s, p, RENAME)?.id;
    let name = str_p(p, "name").map(str::trim).ok_or_else(|| bad(RENAME, "need `name` (the name field belongs to the open window)"))?;
    if name.is_empty() {
        return Err(bad(RENAME, "a script needs a name"));
    }
    if name.len() > MAX_NAME {
        return Err(bad(RENAME, format!("a name is at most {MAX_NAME} bytes")));
    }
    s.execute("clip.rename", json!({"item": item.0, "name": name}))?;
    Ok(json!({"item": item.0, "name": name}))
}

/// The script as plain text: its lines in order, without the blank rows before and after.
pub fn plain_text(doc: &ScriptDocument) -> String {
    let lines: Vec<&str> = doc.lines.iter().map(|l| l.text.trim_end()).collect();
    let first = lines.iter().position(|l| !l.trim().is_empty());
    let last = lines.iter().rposition(|l| !l.trim().is_empty());
    match (first, last) {
        (Some(a), Some(b)) => {
            let mut out = lines[a..=b].join("\n");
            out.push('\n');
            out
        }
        _ => String::new(),
    }
}

fn text(s: &mut Session, p: &Value) -> Result<Value> {
    let it = script(s, p, TEXT)?;
    let doc = it.as_script().ok_or_else(|| bad(TEXT, "not a script"))?;
    let text = plain_text(doc);
    Ok(json!({"item": it.id.0, "name": it.name, "text": text, "lines": text.lines().count()}))
}

/// The path `p` asks for, `.txt` added when it has no extension.
pub fn export_path(p: &Value) -> Result<String> {
    let path = str_p(p, "path").map(str::trim).filter(|p| !p.is_empty()).ok_or_else(|| bad(EXPORT_TEXT, "need `path`"))?;
    let has_ext = std::path::Path::new(path).extension().is_some();
    Ok(if has_ext { path.to_string() } else { format!("{path}.txt") })
}

/// What [`export_text`] writes and where: `(path, text, name)`. Read on the UI thread, written anywhere.
pub fn export_job(s: &Session, p: &Value) -> Result<(String, String, String)> {
    let path = export_path(p)?;
    let it = script(s, p, EXPORT_TEXT)?;
    let doc = it.as_script().ok_or_else(|| bad(EXPORT_TEXT, "not a script"))?;
    Ok((path, plain_text(doc), it.name.clone()))
}

/// Writes an export job's text; the answer the command gives.
pub fn write_export(path: &str, text: &str, name: &str) -> std::result::Result<Value, String> {
    std::fs::write(path, text).map_err(|e| format!("could not write {path}: {e}"))?;
    Ok(json!({"path": path, "name": name, "bytes": text.len(), "lines": text.lines().count()}))
}

fn export_text(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text, name) = export_job(s, p)?;
    write_export(&path, &text, &name).map_err(|e| bad(EXPORT_TEXT, e))
}

/// One beat of a script: its scene label when it has one, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub label: Option<String>,
    pub text: String,
}

impl Beat {
    fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }
    /// `Beat 3: Open on the workbench`, the marker's name.
    fn name(&self, n: usize) -> String {
        let words: Vec<&str> = self.text.split_whitespace().collect();
        let mut short = words.iter().take(NAME_WORDS).copied().collect::<Vec<_>>().join(" ");
        if words.len() > NAME_WORDS {
            short.push('…');
        }
        match &self.label {
            Some(label) if short.is_empty() => format!("{NAME_PREFIX}{n}: {label}"),
            Some(label) => format!("{NAME_PREFIX}{n}: {label} {short}"),
            None => format!("{NAME_PREFIX}{n}: {short}"),
        }
    }
}

/// The beats of `doc`, by scene or by line (see the module doc).
pub fn split_beats(doc: &ScriptDocument, by_scene: bool) -> Vec<Beat> {
    let mut out: Vec<Beat> = Vec::new();
    for line in &doc.lines {
        let text = line.text.trim();
        let label = line.scene.as_deref().map(str::trim).filter(|l| !l.is_empty());
        if by_scene {
            if label.is_some() || out.is_empty() {
                out.push(Beat { label: label.map(str::to_string), text: String::new() });
            }
            if let Some(beat) = out.last_mut()
                && !text.is_empty()
            {
                if !beat.text.is_empty() {
                    beat.text.push('\n');
                }
                beat.text.push_str(text);
            }
        } else if !text.is_empty() {
            out.push(Beat { label: None, text: text.to_string() });
        }
    }
    out.retain(|b| b.label.is_some() || !b.text.is_empty());
    out
}

/// A marker that an earlier run of [`BEATS`] put down: named `Beat <n>: `.
pub fn is_beat(m: &Marker) -> bool {
    m.name.strip_prefix(NAME_PREFIX).and_then(|rest| rest.split_once(':')).is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn beats(s: &mut Session, p: &Value) -> Result<Value> {
    let it = script(s, p, BEATS)?;
    let doc = it.as_script().ok_or_else(|| bad(BEATS, "not a script"))?;
    let by_scene = match str_p(p, "by") {
        None => doc.lines.iter().any(|l| l.scene.as_deref().is_some_and(|x| !x.trim().is_empty())),
        Some("scene") => true,
        Some("line") => false,
        Some(other) => return Err(bad(BEATS, format!("`by` is \"line\" or \"scene\", not {other:?}"))),
    };
    let list = split_beats(doc, by_scene);
    if list.is_empty() {
        return Err(bad(BEATS, "the script has no words yet"));
    }
    let name = it.name.clone();
    let wps = f64_p(p, "wordsPerSecond").unwrap_or(WORDS_PER_SECOND);
    if !(wps.is_finite() && wps > 0.0) {
        return Err(bad(BEATS, "`wordsPerSecond` must be above zero"));
    }
    let mut seconds: Vec<f64> = list.iter().map(|b| (b.words() as f64 / wps).max(MIN_BEAT_SECONDS)).collect();
    if let Some(fit) = f64_p(p, "fit") {
        if !(fit.is_finite() && fit >= MIN_BEAT_SECONDS) {
            return Err(bad(BEATS, "`fit` is the film's length in seconds, at least one"));
        }
        let total: f64 = seconds.iter().sum();
        for x in &mut seconds {
            *x *= fit / total;
        }
    }
    let start = sequence_time_p(s, p, "", BEATS)?.unwrap_or_else(|| s.playhead());
    let ticks = |secs: f64| Tick((secs * TICKS_PER_SECOND as f64).round() as i64);
    let mut placed = Vec::with_capacity(list.len());
    let mut at = start;
    for (n, (beat, secs)) in list.iter().zip(&seconds).enumerate() {
        let len = ticks(*secs);
        placed.push((at, len, beat.name(n + 1), beat.text.clone()));
        at = Tick(at.0 + len.0);
    }
    let answer: Vec<Value> = placed
        .iter()
        .map(|(at, len, name, _)| json!({"name": name, "seconds": at.0 as f64 / TICKS_PER_SECOND as f64, "length": len.0 as f64 / TICKS_PER_SECOND as f64}))
        .collect();
    let replaced = s.edit_sequence("Script Beats to Timeline", |q, ctx, _| {
        let before = q.markers.len();
        q.markers.retain(|m| !is_beat(m));
        let replaced = before - q.markers.len();
        for (at, len, name, text) in placed {
            q.markers.push(Marker {
                url: String::new(),
                author: String::new(),
                custom_color: None,
                id: MarkerId(ctx.alloc()),
                start: at,
                duration: len,
                name,
                comment: text,
                kind: MarkerKind::Comment,
                color: COLOR,
            });
        }
        q.markers.sort_by_key(|m| m.start);
        Ok(replaced)
    })?;
    Ok(
        json!({"script": name, "by": if by_scene { "scene" } else { "line" }, "beats": answer, "replaced": replaced, "end": at.0 as f64 / TICKS_PER_SECOND as f64}),
    )
}

#[cfg(test)]
#[path = "hyprcut_script_tests.rs"]
mod tests;
