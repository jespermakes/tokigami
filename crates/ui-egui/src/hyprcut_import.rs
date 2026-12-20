//! Hyprcut's quick import (Jesper Makes fork): a keyboard picker in place of the system file
//! dialog. It lists the media files near the film (the film's own folder, the folders its footage
//! already comes from, Downloads), newest first. Type to narrow, Enter imports, Shift+Enter also
//! puts the files on the timeline at the playhead. A query that starts with `/` or `~` browses
//! that folder instead, so any file on the machine is a few keys away.
//!
//! The folders are read by a worker thread, so a slow drive never holds up the window.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use egui::{Align2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::{Palette, Tokens};
use crate::hyprcut_import_choices::{self as choices, Chip, Counting, Kind};
use filmcraft_engine::hyprcut_import_window as cmd;

const ROWS: usize = 14;
const ROW_H: f32 = 30.0;
const WIDTH: f32 = 860.0;
/// Folders below a root that are read, and the most files kept: enough for a film's box, small
/// enough that a root set on a whole drive stays quick.
const DEPTH: usize = 4;
const MAX_FILES: usize = 40_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    /// The path in lower case, for matching.
    pub key: String,
    pub modified: Option<SystemTime>,
    pub size: u64,
    pub dir: bool,
}

struct Picker {
    query: String,
    sel: usize,
    /// Files marked with Tab, in the order they were marked: the order they are imported in.
    marked: Vec<String>,
    files: Arc<Mutex<Vec<Found>>>,
    scanning: Arc<AtomicBool>,
    roots: Vec<PathBuf>,
    in_film: HashSet<String>,
    focus: bool,
    /// Picking a film to open (project files) instead of media to import.
    film: bool,
    /// A folder a `/` query browses, listed by a worker: the folder and everything in it.
    listed: Arc<Mutex<Listing>>,
    /// The folder a worker is listing now.
    listing: Option<PathBuf>,
    /// The narrowed list of the last frame, kept until the query or the scan moves on.
    shown: Option<Shown>,
    /// Which kind of file the list shows.
    kind: Kind,
    /// The list of the last frame narrowed to `kind`, with what it was made from.
    kinded: Option<(Arc<Vec<Found>>, Kind, Arc<Vec<Found>>)>,
    /// What the window listed last frame and the folder it browsed: what a command acts on.
    last: Arc<Vec<Found>>,
    browsing: Option<PathBuf>,
    /// The marked paths that are folders (imported as bins).
    dirs: HashSet<String>,
    /// What the browsed folder holds all the way down, counted by a worker.
    counting: Arc<Mutex<Counting>>,
    /// The open film's folder: what Sync takes while no folder is browsed.
    film_dir: Option<PathBuf>,
}

/// What the picker showed: its query, how many files the scan had then, the list and when.
struct Shown {
    query: String,
    files: usize,
    list: Arc<Vec<Found>>,
    total: usize,
    at: std::time::Instant,
}

static PICKER: Mutex<Option<Picker>> = Mutex::new(None);

fn is_media(path: &Path) -> bool {
    let Some(ext) = path.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    filmcraft_media::VIDEO_EXTENSIONS.iter().chain(filmcraft_media::AUDIO_EXTENSIONS).chain(filmcraft_media::STILL_EXTENSIONS).any(|e| *e == ext)
}

/// What the picker lists: project files when a film is being opened; media otherwise, and the cuts
/// other editors write that Import from Another Editor reads on its worker (Premiere, FCPXML,
/// Premiere XML, OTIO, Kdenlive, EDL, AAF, OMF).
fn wanted(path: &Path, film: bool) -> bool {
    let premiere = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("prproj"));
    if film {
        premiere || filmcraft_engine::hyprcut_format::is_film(path)
    } else {
        is_media(path) || crate::hyprcut_interchange::on_worker(&path.to_string_lossy())
    }
}

fn found(path: &Path, dir: bool) -> Found {
    found_with(path, dir, std::fs::metadata(path).ok())
}

/// [`found`] with the file's metadata already read (the scan has it from the folder listing).
fn found_with(path: &Path, dir: bool, meta: Option<std::fs::Metadata>) -> Found {
    let path = path.to_string_lossy().into_owned();
    Found { key: path.to_lowercase(), path, modified: meta.as_ref().and_then(|m| m.modified().ok()), size: meta.map_or(0, |m| m.len()), dir }
}

/// Folders to look in: the film's folder, each folder its media already comes from, Downloads.
/// A folder inside another one on the list is dropped, the walk reaches it anyway.
pub fn roots(project: Option<&str>, media: &[String], home: Option<&Path>) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    if let Some(dir) = project.and_then(|p| Path::new(p).parent()) {
        all.push(dir.to_path_buf());
    }
    all.extend(media.iter().filter_map(|m| Path::new(m).parent()).map(Path::to_path_buf));
    if let Some(home) = home {
        all.push(home.join("Downloads"));
    }
    let mut kept: Vec<PathBuf> = Vec::new();
    for dir in all {
        if dir.as_os_str().is_empty() || kept.iter().any(|k| dir.starts_with(k)) {
            continue;
        }
        kept.retain(|k| !k.starts_with(&dir));
        kept.push(dir);
    }
    kept
}

/// Where films sit on the drives: the `projects` folder of each drive under `mnt` (his drives), and
/// each drive the desktop mounted under `run_media` (`/run/media/$USER`, where Omarchy's file
/// manager puts a USB drive), all of it. Runs on the scan's worker.
fn drive_roots(mnt: &Path, run_media: Option<&Path>) -> Vec<PathBuf> {
    let list = |dir: &Path| std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    let mut out: Vec<PathBuf> = list(mnt).into_iter().map(|d| d.join("projects")).filter(|p| p.is_dir()).collect();
    if let Some(run_media) = run_media {
        out.extend(list(run_media).into_iter().filter(|p| p.is_dir()));
    }
    out
}

/// `/run/media/$USER`, where the desktop mounts removable drives.
fn run_media() -> Option<PathBuf> {
    let user = std::env::var_os("USER").filter(|u| !u.is_empty())?;
    Some(Path::new("/run/media").join(user))
}

fn scan(mut roots: Vec<PathBuf>, files: Arc<Mutex<Vec<Found>>>, scanning: Arc<AtomicBool>, film: bool) {
    if film {
        let drives = drive_roots(Path::new("/mnt"), run_media().as_deref());
        for dir in drives {
            if !roots.iter().any(|k| dir.starts_with(k)) {
                roots.retain(|k| !k.starts_with(&dir));
                roots.push(dir);
            }
        }
    }
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = roots.into_iter().map(|r| (r, 0)).collect();
    let mut total = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if !scanning.load(Ordering::Relaxed) || total >= MAX_FILES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut batch = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // the listing says what each entry is: only a link is followed with a stat, and a wanted
            // file is stat'ed once for its size and time (SP-09: it was twice, and every other
            // file once)
            let Ok(kind) = entry.file_type() else { continue };
            let linked = if kind.is_symlink() { std::fs::metadata(&path).ok() } else { None };
            if kind.is_dir() || linked.as_ref().is_some_and(std::fs::Metadata::is_dir) {
                if depth < DEPTH {
                    queue.push_back((path, depth + 1));
                }
            } else if wanted(&path, film) {
                let meta = if kind.is_symlink() { linked } else { entry.metadata().ok() };
                batch.push(found_with(&path, false, meta));
            }
        }
        total += batch.len();
        if let Ok(mut all) = files.lock() {
            all.extend(batch);
        }
    }
    scanning.store(false, Ordering::Relaxed);
}

/// What a query that names a folder shows: the folder to list and the words to narrow it by.
pub fn browse_target(query: &str, home: Option<&Path>) -> Option<(PathBuf, String)> {
    let full = match (query.strip_prefix('~'), home) {
        (Some(rest), Some(home)) => format!("{}{rest}", home.to_string_lossy()),
        _ => query.to_string(),
    };
    if !full.starts_with('/') {
        return None;
    }
    let cut = full.rfind('/').unwrap_or(0);
    Some((PathBuf::from(if cut == 0 { "/" } else { &full[..cut] }), full[cut + 1..].to_lowercase()))
}

/// Everything a folder holds that the picker can show, folders first. Runs on a worker: on a
/// sleeping drive the first `read_dir` alone can take seconds.
fn browse(dir: &Path, film: bool) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Found> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let path = e.path();
            let dir = path.is_dir();
            (dir || wanted(&path, film)).then(|| found(&path, dir))
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.key.cmp(&b.key)));
    out
}

/// The folder listings a `/` query asked for. Each ask has an id; only the answer to the latest ask
/// is kept, so a slow listing of a folder the query has left can never replace the one it is on
/// (it did, and the picker then showed nothing for that folder and never asked again).
#[derive(Default)]
struct Listing {
    /// The latest ask.
    want: u64,
    /// The answer to it: the folder and everything in it.
    got: Option<(PathBuf, Vec<Found>)>,
}

impl Listing {
    /// A new ask; returns its id.
    fn ask(&mut self) -> u64 {
        self.want += 1;
        self.got = None;
        self.want
    }
    /// A worker's answer to ask `id`; dropped when a later ask was made.
    fn answer(&mut self, id: u64, dir: PathBuf, all: Vec<Found>) {
        if id == self.want {
            self.got = Some((dir, all));
        }
    }
    /// What `dir` holds, once the latest ask's answer for it is in.
    fn of(&self, dir: &Path) -> Option<&[Found]> {
        self.got.as_ref().filter(|(d, _)| d == dir).map(|(_, all)| all.as_slice())
    }
}

/// The entries of a listed folder whose name holds `rest` (already lower case).
pub fn named(listed: &[Found], rest: &str) -> Vec<Found> {
    listed.iter().filter(|f| f.key.rsplit('/').next().unwrap_or("").contains(rest)).cloned().collect()
}

/// The list for this frame. A `/` query shows the folder a worker listed (nothing until it is
/// in); any other query narrows the scanned files again only when the query changed or the scan
/// found more, at most every 200 ms while it runs: 40,000 files filtered and sorted every frame
/// cost a weak laptop most of its frame.
fn view(picker: &mut Picker, ctx: &egui::Context, query: &str, target: Option<&(PathBuf, String)>) -> (Arc<Vec<Found>>, usize) {
    if let Some((dir, rest)) = target {
        let listed = picker.listed.lock().ok().and_then(|l| l.of(dir).map(|all| named(all, rest)));
        if let Some(list) = listed {
            let n = list.len();
            return (Arc::new(list), n);
        }
        if picker.listing.as_ref() != Some(dir) {
            picker.listing = Some(dir.clone());
            let id = picker.listed.lock().map_or(0, |mut l| l.ask());
            let (dir, film, slot, ctx) = (dir.clone(), picker.film, picker.listed.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("hyprcut-import-browse".into()).spawn(move || {
                let all = browse(&dir, film);
                if let Ok(mut l) = slot.lock() {
                    l.answer(id, dir, all);
                }
                ctx.request_repaint();
            });
        }
        return (Arc::new(Vec::new()), 0);
    }
    let files = picker.files.lock().map(|f| f.len()).unwrap_or(0);
    let fresh = picker.shown.as_ref().is_some_and(|s| s.query == query && (s.files == files || s.at.elapsed() < std::time::Duration::from_millis(200)));
    if !fresh {
        let all = picker.files.lock().map(|f| narrow(&f, query)).unwrap_or_default();
        picker.shown = Some(Shown { query: query.to_string(), files, list: Arc::new(all), total: files, at: std::time::Instant::now() });
    }
    picker.shown.as_ref().map_or_else(|| (Arc::new(Vec::new()), 0), |s| (s.list.clone(), s.total))
}

/// The files whose path holds every word of the query, newest first.
pub fn narrow(files: &[Found], query: &str) -> Vec<Found> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut out: Vec<Found> = files.iter().filter(|f| words.iter().all(|w| f.key.contains(w))).cloned().collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.key.cmp(&b.key)));
    out
}

/// How long ago, short: "now", "12 min", "3 h", "5 d", "7 w".
pub fn age(secs: u64) -> String {
    match secs {
        0..=59 => "now".into(),
        60..=3_599 => format!("{} min", secs / 60),
        3_600..=86_399 => format!("{} h", secs / 3_600),
        86_400..=1_209_599 => format!("{} d", secs / 86_400),
        _ => format!("{} w", secs / 604_800),
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// `file.import` with no paths: open the picker instead of the system dialog. False (stock
/// behaviour) when the skin is off or the caller asked for the system dialog with `native`.
pub fn open(app: &FilmcraftApp, params: &Value) -> bool {
    if !crate::hyprcut::enabled() || params.get("native").is_some() {
        return false;
    }
    let media: Vec<String> = app
        .session
        .project
        .items
        .values()
        .filter_map(|i| match i.as_media().map(|m| &m.media) {
            Some(filmcraft_project::MediaRef::File { path }) => Some(path.clone()),
            _ => None,
        })
        .collect();
    let roots = roots(app.session.path.as_deref(), &media, home().as_deref());
    // the files as the drive spells them, so a sync count can tell new from known
    let known = media.iter().map(|m| app.session.media.follow(m).unwrap_or_else(|_| m.clone())).collect();
    let film_dir = app.session.path.as_deref().and_then(|p| Path::new(p).parent()).filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf);
    let started = start(roots, known, false, String::new());
    if let Ok(mut slot) = PICKER.lock()
        && let Some(p) = slot.as_mut()
    {
        p.film_dir = film_dir;
    }
    started
}

/// Folders to look for films in: where the recent films and the open one live, the `projects`
/// folder of every drive under `/mnt`, and the home folder.
pub fn film_roots(recent: &[String], open: Option<&str>, drives: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
    let mut all: Vec<String> = open.into_iter().map(str::to_string).collect();
    all.extend(recent.iter().cloned());
    let mut kept = roots(None, &all, None);
    for dir in drives.iter().cloned().chain(home.map(Path::to_path_buf)) {
        if !kept.iter().any(|k| dir.starts_with(k)) {
            kept.retain(|k| !k.starts_with(&dir));
            kept.push(dir);
        }
    }
    kept
}

/// `file.open` with no path: the same picker, listing films. False (stock behaviour) when the
/// skin is off or the caller asked for the system dialog with `native`.
pub fn open_film(app: &FilmcraftApp, params: &Value) -> bool {
    if !crate::hyprcut::enabled() || params.get("native").is_some() {
        return false;
    }
    // the drives' `projects` folders are found by the scan's worker: on a sleeping network drive
    // even asking whether the folder is there can take seconds
    let roots = film_roots(&app.session.prefs.general.recent_projects, app.session.path.as_deref(), &[], home().as_deref());
    start(roots, HashSet::new(), true, String::new())
}

/// Start's "from premiere": the film picker, narrowed to Premiere projects (the query reads
/// `prproj`, so clearing it shows every film). The one picked opens as a new film through
/// `file.open`, which reads a Premiere project on a worker (`hyprcut_premiere`).
pub fn open_premiere(app: &FilmcraftApp) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    let roots = film_roots(&app.session.prefs.general.recent_projects, app.session.path.as_deref(), &[], home().as_deref());
    start(roots, HashSet::new(), true, "prproj".into())
}

impl Picker {
    fn new(roots: Vec<PathBuf>, in_film: HashSet<String>, film: bool, query: String, files: Arc<Mutex<Vec<Found>>>, scanning: Arc<AtomicBool>) -> Picker {
        Picker {
            query,
            sel: 0,
            marked: Vec::new(),
            files,
            scanning,
            roots,
            in_film,
            focus: true,
            film,
            listed: Arc::default(),
            listing: None,
            shown: None,
            kind: Kind::All,
            kinded: None,
            last: Arc::default(),
            browsing: None,
            dirs: HashSet::new(),
            counting: Arc::default(),
            film_dir: None,
        }
    }

    /// Mark `f`, or unmark it; a marked folder is remembered as one.
    fn mark(&mut self, f: &Found) {
        toggle(&mut self.marked, &f.path);
        if f.dir && self.marked.contains(&f.path) {
            self.dirs.insert(f.path.clone());
        } else {
            self.dirs.remove(&f.path);
        }
    }
}

fn start(roots: Vec<PathBuf>, in_film: HashSet<String>, film: bool, query: String) -> bool {
    let files = Arc::new(Mutex::new(Vec::new()));
    let scanning = Arc::new(AtomicBool::new(true));
    {
        let (roots, files, scanning) = (roots.clone(), files.clone(), scanning.clone());
        if std::thread::Builder::new().name("hyprcut-import-scan".into()).spawn(move || scan(roots, files, scanning, film)).is_err() {
            return false;
        }
    }
    if let Ok(mut slot) = PICKER.lock() {
        if let Some(old) = slot.take() {
            old.scanning.store(false, Ordering::Relaxed);
        }
        *slot = Some(Picker::new(roots, in_film, film, query, files, scanning));
    }
    true
}

/// Whether the quick import window is open. It is modal: while it is, a key fires no command
/// behind it (Ctrl+3 would cut to camera 3 as it shows audio).
pub fn is_open() -> bool {
    PICKER.lock().is_ok_and(|p| p.is_some())
}

/// Mark `path`, or unmark it when it is marked; a new mark goes last.
fn toggle(marked: &mut Vec<String>, path: &str) {
    match marked.iter().position(|m| m == path) {
        Some(i) => {
            marked.remove(i);
        }
        None => marked.push(path.to_string()),
    }
}

/// A pasted address as a path: no `file://` in front (its `%20` and other escapes decoded), no
/// quotes or spaces around it. A plain path is taken as typed.
pub fn pasted(query: &str) -> String {
    let q = query.trim().trim_matches(|c| c == '"' || c == '\'');
    q.strip_prefix("file://").map_or_else(|| q.to_string(), unescape)
}

/// `%XX` escapes of a file URI as the bytes they stand for; a `%` that escapes nothing stays.
fn unescape(uri: &str) -> String {
    let b = uri.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn close(slot: &mut Option<Picker>) {
    if let Some(p) = slot.take() {
        p.scanning.store(false, Ordering::Relaxed);
        Counting::stop(&p.counting);
    }
}

/// Import `paths`; with `place` also put files on the timeline at the playhead, on free tracks.
/// The paths in `dirs` are folders: they come in through Media Browser's Import, each a bin
/// named after it with a bin for each sub-folder, files and folders together in one undo step.
fn import(app: &mut FilmcraftApp, ctx: &egui::Context, paths: &[String], dirs: &HashSet<String>, place: bool) {
    let bin = app.import_bin().0;
    // a Premiere project is read on a worker, its footage found (hyprcut_premiere.rs)
    let (premiere, paths): (Vec<String>, Vec<String>) =
        paths.iter().cloned().partition(|p| !dirs.contains(p) && filmcraft_engine::hyprcut_relink::is_premiere(p));
    for p in &premiere {
        if let Err(e) = crate::hyprcut_premiere::start_import(app, p, Some(bin)) {
            app.ui.status = e;
        }
    }
    // a cut from another editor goes the way File > Import from Another Editor sends it: the worker
    let (cuts, paths): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| !dirs.contains(p) && crate::hyprcut_interchange::on_worker(p));
    for p in &cuts {
        if let Err(e) = crate::menus::invoke(app, ctx, filmcraft_engine::hyprcut_interchange::IMPORT, json!({"path": p, "bin": bin})) {
            app.ui.status = e;
        }
    }
    if paths.is_empty() {
        return;
    }
    if paths.iter().any(|p| dirs.contains(p)) {
        let tops: Vec<String> = paths
            .iter()
            .filter(|p| dirs.contains(*p))
            .map(|p| Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned()))
            .collect();
        // folders sync: only what is not in the film comes in, into the bins already there. The
        // walk is asked on the worker too (hyprcut_prefetch keeps its listings)
        let params = json!({"paths": paths, "bin": bin});
        crate::hyprcut_import_ahead::execute(app, cmd::SYNC, params, move |app, r| app.ui.status = choices::folders_said(r, &tops, place));
    } else {
        let paths = paths.as_slice();
        let placed = place && app.session.active_sequence().is_some();
        let cmd = if placed { "edit.pasteMedia" } else { "file.import" };
        let n = paths.len();
        // the drive is asked on a worker first (hyprcut_import_ahead); the status says what came of it
        crate::hyprcut_import_ahead::execute(app, cmd, json!({"paths": paths, "bin": bin}), move |app, r| app.ui.status = imported(r, n, place, placed));
    }
    if app.ui.mode == crate::state::Mode::Import {
        app.ui.mode = crate::state::Mode::Edit;
    }
}

/// The status after an import of `n` files: how many came in (from the answer, not the request)
/// and what went wrong with the rest.
fn imported(r: Result<Value, String>, n: usize, place: bool, placed: bool) -> String {
    let v = match r {
        Err(e) => return e,
        Ok(v) => v,
    };
    let got = v.get("items").and_then(Value::as_array).map_or(n, Vec::len);
    let errs: Vec<&str> = v.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let what = if got < n { tlf!("{got} of {files}", got = got, files = count(n)) } else { count(got) };
    let done = if placed && got > 0 {
        tlf!("Imported {what} and put on the timeline", what = what)
    } else if place && !placed {
        tlf!("Imported {what} (no sequence yet, nothing put on the timeline)", what = what)
    } else {
        tlf!("Imported {what}", what = what)
    };
    if errs.is_empty() { done } else { format!("{done}; {}", errs.join("; ")) }
}

fn count(n: usize) -> String {
    if n == 1 { tl!("1 file").to_string() } else { tlf!("{n} files", n = n) }
}

/// What a choice asks the window to do: from a key, a click, the palette or an agent.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    /// Import the whole folder: `path`, or the one being browsed.
    Folder {
        path: Option<String>,
        place: bool,
    },
    /// Mark or unmark `path`, or the chosen row (then the next row is chosen).
    Mark(Option<String>),
    MarkAll,
    MarkNone,
    /// Show one kind; the next one when `None`.
    Kind(Option<Kind>),
    /// Import the marked rows, or the chosen one; a folder chosen with nothing marked is walked into.
    Go {
        place: bool,
    },
}

impl Act {
    /// The choice a command id asks for; `None` for any other command.
    fn of(id: &str, params: &Value) -> Option<Result<Act, String>> {
        let place = params.get("place").and_then(Value::as_bool).unwrap_or(false);
        let path = params.get("path").and_then(Value::as_str).map(str::to_string);
        Some(Ok(match id {
            cmd::FOLDER => Act::Folder { path, place },
            cmd::MARK => Act::Mark(path),
            cmd::MARK_ALL => Act::MarkAll,
            cmd::MARK_NONE => Act::MarkNone,
            cmd::KIND => match params.get("kind").and_then(Value::as_str) {
                None => Act::Kind(None),
                Some(w) => match Kind::from_word(w) {
                    Some(k) => Act::Kind(Some(k)),
                    None => return Some(Err(format!("{id}: kind is one of all, video, audio, stills, not {w:?}"))),
                },
            },
            cmd::GO => Act::Go { place },
            _ => return None,
        }))
    }
}

/// What is left to do once a choice changed the picker.
#[derive(Debug, PartialEq)]
enum Then {
    Stay,
    Browse(String),
    Import { paths: Vec<String>, dirs: HashSet<String>, place: bool },
    Open(String),
}

/// Apply a choice to the picker, on the list it showed last.
fn act(picker: &mut Picker, a: Act) -> Result<Then, String> {
    let current = picker.last.get(picker.sel).cloned();
    if picker.film && !matches!(a, Act::Go { .. }) {
        return Err(tl!("a film opens by itself: choose it and press Enter").to_string());
    }
    match a {
        Act::Folder { path, place } => {
            let dir = path
                .or_else(|| picker.browsing.as_ref().or(picker.film_dir.as_ref()).map(|d| d.to_string_lossy().into_owned()))
                .ok_or_else(|| tl!("no folder to import: type / and the folder's path first").to_string())?;
            Ok(Then::Import { paths: vec![dir.clone()], dirs: HashSet::from([dir]), place })
        }
        Act::Mark(path) => {
            let f = match &path {
                Some(p) => picker.last.iter().find(|f| &f.path == p).cloned().ok_or_else(|| tlf!("{path} is not listed", path = p))?,
                None => current.ok_or_else(|| tl!("nothing listed to mark").to_string())?,
            };
            picker.mark(&f);
            if path.is_none() {
                picker.sel = (picker.sel + 1).min(picker.last.len().saturating_sub(1));
            }
            Ok(Then::Stay)
        }
        Act::MarkAll => {
            // with one kind shown, all of that kind: its folders would bring the other kinds too
            let files_only = picker.kind != Kind::All;
            let list = picker.last.clone();
            for f in list.iter().filter(|f| !(files_only && f.dir)) {
                if !picker.marked.contains(&f.path) {
                    picker.mark(f);
                }
            }
            Ok(Then::Stay)
        }
        Act::MarkNone => {
            picker.marked.clear();
            picker.dirs.clear();
            Ok(Then::Stay)
        }
        Act::Kind(k) => {
            picker.kind = k.unwrap_or_else(|| picker.kind.next());
            picker.sel = 0;
            Ok(Then::Stay)
        }
        Act::Go { place } => {
            if picker.marked.is_empty()
                && let Some(f) = current.as_ref().filter(|f| f.dir)
            {
                return Ok(Then::Browse(f.path.clone()));
            }
            let paths: Vec<String> = if picker.marked.is_empty() { current.into_iter().map(|f| f.path).collect() } else { picker.marked.clone() };
            let Some(first) = paths.first() else { return Err(tl!("nothing to import here").to_string()) };
            if picker.film {
                return Ok(Then::Open(first.clone()));
            }
            let dirs = paths.iter().filter(|p| picker.dirs.contains(*p)).cloned().collect();
            Ok(Then::Import { paths, dirs, place })
        }
    }
}

/// Walk into `dir`: the query becomes its path, the cursor at the end.
fn walk_into(picker: &mut Picker, ctx: &egui::Context, dir: &str) {
    picker.query = format!("{dir}/");
    picker.sel = 0;
    picker.focus = true;
    if let Some(mut state) = egui::TextEdit::load_state(ctx, egui::Id::unique("hyprcut-import-query")) {
        let end = egui::text::CCursor::new(picker.query.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ctx, egui::Id::unique("hyprcut-import-query"));
    }
}

/// Carry out what a choice left to do; the picker closes for an import or a film.
fn finish(app: &mut FilmcraftApp, ctx: &egui::Context, mut slot: std::sync::MutexGuard<'_, Option<Picker>>, then: Then) {
    match then {
        Then::Stay => {}
        Then::Browse(dir) => {
            if let Some(p) = slot.as_mut() {
                walk_into(p, ctx, &dir);
            }
        }
        Then::Import { paths, dirs, place } => {
            close(&mut slot);
            drop(slot);
            import(app, ctx, &paths, &dirs, place);
        }
        Then::Open(path) => {
            close(&mut slot);
            drop(slot);
            crate::hyprcut_home::open_recent(app, ctx, &path);
        }
    }
}

/// `menus::route` hook: the quick import's choices as commands (`hyprcut.import.*`), so the
/// palette and an agent can do what its keys and buttons do. Import Whole Folder with a `path`
/// works with the window closed too.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    let a = match Act::of(id, params)? {
        Ok(a) => a,
        Err(e) => return Some(Err(e)),
    };
    let Ok(mut slot) = PICKER.lock() else { return Some(Err("the quick import is busy".into())) };
    let Some(picker) = slot.as_mut() else {
        return Some(match a {
            Act::Folder { path: Some(path), place } => {
                drop(slot);
                import(app, ctx, std::slice::from_ref(&path), &HashSet::from([path.clone()]), place);
                Ok(json!({"importing": path}))
            }
            _ => Err(tl!("the quick import is not open: open it with File > Import (Ctrl+I)").to_string()),
        });
    };
    let then = match act(picker, a) {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    let state = json!({"marked": picker.marked, "kind": picker.kind.word(), "query": picker.query});
    let answer = match &then {
        Then::Import { paths, .. } => json!({"importing": paths}),
        Then::Open(path) => json!({"opening": path}),
        _ => state,
    };
    finish(app, ctx, slot, then);
    Some(Ok(answer))
}

/// The list narrowed to the kind shown; kept while the list and the kind stay the same (the
/// scan's list can hold 40,000 files).
fn kinded(picker: &mut Picker, list: &Arc<Vec<Found>>) -> Arc<Vec<Found>> {
    let kind = picker.kind;
    if kind == Kind::All {
        return list.clone();
    }
    if let Some((from, k, out)) = &picker.kinded
        && Arc::ptr_eq(from, list)
        && *k == kind
    {
        return out.clone();
    }
    let out = Arc::new(list.iter().filter(|f| kind.shows(f)).cloned().collect::<Vec<_>>());
    picker.kinded = Some((list.clone(), kind, out.clone()));
    out
}

const KIND_KEYS: [egui::Key; 4] = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4];

/// The words the window's choices show this frame, made before drawing so the chips can borrow them.
struct Words {
    folder: String,
    can_folder: bool,
    go: String,
    kinds: Vec<String>,
    /// Where the list comes from.
    place: String,
    marked: usize,
    film: bool,
    kind: Kind,
}

impl Words {
    fn new(picker: &Picker, target: &Option<(PathBuf, String)>, sync_dir: Option<&Path>, held: Option<&Option<choices::Held>>) -> Words {
        let film = picker.film;
        let name = sync_dir.map(|dir| dir.file_name().map_or_else(|| dir.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()));
        let short = match held {
            Some(Some(h)) => h.short(),
            Some(None) => tl!("counting…").to_string(),
            None => String::new(),
        };
        let can_folder = name.is_some() && !matches!(held, Some(Some(h)) if h.fresh() == 0);
        let folder = match &name {
            Some(name) => tlf!("Sync {name}/ into the film  ·  {held}", name = name, held = short),
            None => tl!("Sync a whole folder: type / and its path").to_string(),
        };
        let marked = picker.marked.len();
        let go = if film {
            tl!("open").to_string()
        } else if marked > 0 {
            tlf!("import {n} marked", n = marked)
        } else {
            tl!("import").to_string()
        };
        let kinds = Kind::EVERY.iter().map(|k| k.label()).collect();
        let place = match target {
            Some((dir, _)) => tlf!("browsing {folder}", folder = dir.to_string_lossy()),
            None => {
                let mut places: Vec<String> = picker.roots.iter().map(|r| r.to_string_lossy().into_owned()).collect();
                if film {
                    places.push("/mnt/*/projects".into());
                    places.push("/run/media/*".into());
                }
                tlf!("looking in {places}", places = places.join("  ·  "))
            }
        };
        Words { folder, can_folder, go, kinds, place, marked, film, kind: picker.kind }
    }

    /// The whole-folder chip, the key chips (in footer order) and the kind chips.
    fn chips(&self, any: bool) -> (Chip<'_>, Vec<Chip<'_>>, Vec<Chip<'_>>) {
        let folder = Chip { id: "folder", label: &self.folder, key: "ctrl+enter", lit: self.can_folder, on: self.can_folder };
        let c = |id, label, key, on| Chip { id, label, key, lit: false, on };
        let keys = if self.film {
            vec![c("go", self.go.as_str(), "enter", any), c("native", tl!("system dialog"), "ctrl+b", true), c("close", tl!("close"), "esc", true)]
        } else {
            vec![
                c("go", self.go.as_str(), "enter", any),
                c("place", tl!("place at playhead"), "shift+enter", any),
                c("mark", tl!("mark"), "tab", any),
                c("all", tl!("mark all"), "ctrl+a", any),
                c("none", tl!("mark none"), "ctrl+d", self.marked > 0),
                c("native", tl!("system dialog"), "ctrl+b", true),
                c("close", tl!("close"), "esc", true),
            ]
        };
        const IDS: [&str; 4] = ["kind.all", "kind.video", "kind.audio", "kind.stills"];
        const KEYS: [&str; 4] = ["ctrl+1", "ctrl+2", "ctrl+3", "ctrl+4"];
        let kinds =
            Kind::EVERY.iter().enumerate().map(|(i, k)| Chip { id: IDS[i], label: &self.kinds[i], key: KEYS[i], lit: self.kind == *k, on: true }).collect();
        (folder, keys, kinds)
    }
}

/// What drawing a part needs: the window's ui, the app (for automation ids), the choices
/// clicked so far and the palette.
struct Pen<'a> {
    ui: &'a mut egui::Ui,
    app: &'a mut FilmcraftApp,
    acts: &'a mut Vec<Act>,
    pal: &'a Palette,
}

/// Where each part of the window goes this frame.
struct Layout {
    film: bool,
    rect: Rect,
    /// The query line.
    line: Rect,
    band_h: f32,
    foot_h: f32,
}

impl Layout {
    /// The query line: what the window does, the field, how many are listed. True when the
    /// query changed.
    fn query_line(&self, ui: &mut egui::Ui, app: &mut FilmcraftApp, picker: &mut Picker, tally: &str, pal: &Palette) -> bool {
        let (p, line, film) = (ui.painter().clone(), self.line, self.film);
        p.text(pos2(line.min.x + 18.0, line.center().y), Align2::LEFT_CENTER, if film { tl!("open") } else { tl!("import") }, Tokens::ui(13.0), pal.accent);
        let field = Rect::from_min_max(pos2(line.min.x + 84.0, line.min.y + 12.0), pos2(line.max.x - 150.0, line.max.y - 12.0));
        let edit = egui::TextEdit::singleline(&mut picker.query)
            .id(egui::Id::unique("hyprcut-import-query"))
            .frame(egui::Frame::NONE)
            .font(Tokens::ui(15.0))
            .text_color(pal.text)
            .hint_text(if film { tl!("type to narrow, paste a path, or / to browse a folder") } else { tl!("type to narrow, or / to browse a folder") })
            .desired_width(field.width());
        let resp = ui.put(field, edit);
        // Tab stays in egui's input for the window (it marks), not the framework's focus order
        crate::framework::host_canvas(ui.ctx(), egui::Id::unique("hyprcut-import-query"));
        app.auto.add("import.query", field, if film { "Open" } else { "Import" });
        if std::mem::take(&mut picker.focus) || !resp.has_focus() {
            resp.request_focus();
        }
        p.text(pos2(line.max.x - 18.0, line.center().y), Align2::RIGHT_CENTER, tally, Tokens::ui(12.0), pal.dim);
        p.line_segment([line.left_bottom(), line.right_bottom()], Stroke::new(1.0, pal.raise));
        resp.changed()
    }

    /// The band under the query line: the whole folder, synced.
    fn band(&self, pen: &mut Pen<'_>, folder: &Chip<'_>) {
        let Pen { ui, app, acts, pal } = pen;
        let pal = *pal;
        if self.band_h <= 0.0 {
            return;
        }
        let band = Rect::from_min_size(pos2(self.rect.min.x, self.line.max.y), vec2(self.rect.width(), self.band_h));
        if folder.show(ui, &mut app.auto, choices::at(band.min.x + 12.0, band.min.y + 7.0, band.width() - 24.0, 30.0), pal) {
            acts.push(Act::Folder { path: None, place: false });
        }
        ui.painter().line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(1.0, pal.raise));
    }

    /// The list, scrolled so the chosen row stays in view. Returns the row clicked; a
    /// Ctrl+click marks instead.
    fn list(&self, pen: &mut Pen<'_>, picker: &Picker, list: &[Found], browsing: bool, note: &str) -> Option<usize> {
        let Pen { ui, app, acts, pal } = pen;
        let pal = *pal;
        let p = ui.painter().clone();
        let top = self.line.max.y + self.band_h;
        let first = picker.sel.saturating_sub(ROWS - 1);
        let now = SystemTime::now();
        let mut clicked = None;
        if list.is_empty() {
            p.text(pos2(self.rect.min.x + 18.0, top + ROW_H / 2.0), Align2::LEFT_CENTER, note, Tokens::ui(13.0), pal.soft);
        }
        for (n, f) in list.iter().enumerate().skip(first).take(ROWS) {
            let r = Rect::from_min_size(pos2(self.rect.min.x, top + (n - first) as f32 * ROW_H), vec2(self.rect.width(), ROW_H));
            let hit = ui.interact(r, egui::Id::unique(("hyprcut-import-row", n)), Sense::click());
            app.auto.add(&format!("import.row.{n}"), r, &f.path);
            if hit.clicked() {
                if ui.input(|i| i.modifiers.command) && !self.film {
                    acts.push(Act::Mark(Some(f.path.clone())));
                } else {
                    clicked = Some(n);
                }
            }
            if n == picker.sel || hit.hovered() {
                p.rect_filled(r, 0.0, if n == picker.sel { pal.sel } else { pal.raise });
            }
            row_text(&p, r, f, picker, browsing, now, pal);
        }
        clicked
    }

    /// The footer: where the list comes from, so a missing file is no mystery; then the keys
    /// (the kinds beside the place in rows). Returns the key chip pressed.
    fn footer(&self, pen: &mut Pen<'_>, place: &str, keys: &[Chip<'_>], kinds: &[Chip<'_>]) -> Option<&'static str> {
        let Pen { ui, app, acts, pal } = pen;
        let pal = *pal;
        let p = ui.painter().clone();
        let foot = Rect::from_min_max(pos2(self.rect.min.x, self.rect.max.y - self.foot_h), self.rect.max);
        p.line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, pal.raise));
        let rows = !self.film;
        let kinds_w: f32 = if rows { kinds.iter().map(|c| c.width(ui) + 6.0).sum() } else { 0.0 };
        let text_right = foot.max.x - 18.0 - kinds_w;
        p.with_clip_rect(Rect::from_min_max(foot.min, pos2(text_right, foot.min.y + 30.0))).text(
            pos2(foot.min.x + 18.0, foot.min.y + 16.0),
            Align2::LEFT_CENTER,
            place,
            Tokens::ui(11.5),
            pal.soft,
        );
        if rows
            && let Some(i) = choices::row(ui, &mut app.auto, kinds, choices::at(text_right + 6.0, foot.min.y + 5.0, foot.max.x - 18.0 - text_right, 22.0), pal)
        {
            acts.push(Act::Kind(Some(Kind::EVERY[i])));
        }
        let line = choices::at(foot.min.x + 12.0, foot.max.y - 34.0, foot.width() - 24.0, 26.0);
        choices::row(ui, &mut app.auto, keys, line, pal).map(|i| keys[i].id)
    }
}

/// One row's words: the name (a folder with its slash), where it is, and on the right how old
/// and how big, or that it is a folder, in the film, or marked (in words, not only the bar).
fn row_text(p: &egui::Painter, r: Rect, f: &Found, picker: &Picker, browsing: bool, now: SystemTime, pal: &Palette) {
    let marked = picker.marked.contains(&f.path);
    if marked {
        p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, ROW_H)), 0.0, pal.accent);
    }
    let path = Path::new(&f.path);
    let name = path.file_name().map_or_else(|| f.path.clone(), |s| s.to_string_lossy().into_owned());
    let name = if f.dir { format!("{name}/") } else { name };
    let known = picker.in_film.contains(&f.path);
    let fg = if known {
        pal.dim
    } else if f.dir {
        pal.accent
    } else {
        pal.text
    };
    let clip = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.max.x - 190.0, r.max.y)));
    let g = clip.layout_no_wrap(name, Tokens::ui(13.5), fg);
    let name_w = g.size().x;
    clip.galley(pos2(r.min.x + 18.0, r.center().y - g.size().y / 2.0), g, fg);
    if !browsing {
        let folder = path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = picker
            .roots
            .iter()
            .find_map(|root| root.parent().and_then(|up| Path::new(&folder).strip_prefix(up).ok()))
            .map_or(folder.clone(), |s| s.to_string_lossy().into_owned());
        clip.text(pos2(r.min.x + 30.0 + name_w, r.center().y), Align2::LEFT_CENTER, folder, Tokens::ui(11.5), pal.dim);
    }
    let right = if known {
        tl!("in film").to_string()
    } else if f.dir {
        tl!("folder").to_string()
    } else {
        let when = f.modified.and_then(|t| now.duration_since(t).ok()).map_or_else(String::new, |d| age(d.as_secs()));
        format!("{when} · {}", choices::size_text(f.size))
    };
    let right = if marked { format!("{} · {right}", tl!("marked")) } else { right };
    p.text(pos2(r.max.x - 18.0, r.center().y), Align2::RIGHT_CENTER, right, Tokens::ui(11.5), if marked { pal.accent } else { pal.dim });
}

/// Draw the picker when it is open. Called once a frame, after the panels.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Ok(mut slot) = PICKER.lock() else { return };
    let Some(picker) = slot.as_mut() else { return };
    let pal = crate::hyprcut::palette();
    let screen = ctx.content_rect();
    let film = picker.film;

    // keys first, so the text field never sees the ones that steer the list; the wider chord
    // first, as a key asked without Shift also takes it with Shift
    let key = |k: egui::Key, m: egui::Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
    let mut escape = key(egui::Key::Escape, egui::Modifiers::NONE);
    let folder_place = key(egui::Key::Enter, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
    let folder = folder_place || key(egui::Key::Enter, egui::Modifiers::COMMAND);
    let place = key(egui::Key::Enter, egui::Modifiers::SHIFT);
    let enter = place || key(egui::Key::Enter, egui::Modifiers::NONE);
    let tab = key(egui::Key::Tab, egui::Modifiers::NONE);
    let all = key(egui::Key::A, egui::Modifiers::COMMAND);
    let none = key(egui::Key::D, egui::Modifiers::COMMAND);
    let kind_key = KIND_KEYS.iter().position(|k| key(*k, egui::Modifiers::COMMAND));
    let mut native = key(egui::Key::B, egui::Modifiers::COMMAND);
    let step = i64::from(key(egui::Key::ArrowDown, egui::Modifiers::NONE)) - i64::from(key(egui::Key::ArrowUp, egui::Modifiers::NONE))
        + ROWS as i64 * (i64::from(key(egui::Key::PageDown, egui::Modifiers::NONE)) - i64::from(key(egui::Key::PageUp, egui::Modifiers::NONE)));

    let query = pasted(&picker.query);
    let target = browse_target(&query, home().as_deref());
    let scanning = picker.scanning.load(Ordering::Relaxed);
    let (list, total) = view(picker, ctx, &query, target.as_ref());
    let list = kinded(picker, &list);
    let reading = target.as_ref().is_some_and(|(dir, _)| picker.listed.lock().map_or(true, |l| l.of(dir).is_none()));
    let scanning = scanning || reading;
    picker.sel = (picker.sel as i64 + step).clamp(0, list.len().saturating_sub(1) as i64) as usize;
    picker.last = list.clone();
    picker.browsing = target.as_ref().map(|(dir, _)| dir.clone());
    let sync_dir = picker.browsing.clone().or_else(|| picker.film_dir.clone()).filter(|_| !film);
    let held = sync_dir.as_ref().map(|dir| Counting::of(&picker.counting, dir, &picker.in_film, ctx));
    if scanning || matches!(held, Some(None)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }

    let mut acts: Vec<Act> = Vec::new();
    if folder {
        acts.push(Act::Folder { path: None, place: folder_place });
    }
    if tab && !film {
        acts.push(Act::Mark(None));
    }
    if all && !film {
        acts.push(Act::MarkAll);
    }
    if none && !film {
        acts.push(Act::MarkNone);
    }
    if let Some(i) = kind_key.filter(|_| !film) {
        acts.push(Act::Kind(Some(Kind::EVERY[i])));
    }

    // the shape: the query line, the sync band, the list and the footer
    let band_h = if film { 0.0 } else { 44.0 };
    let foot_h = 70.0;
    let rows = list.len().clamp(1, ROWS);
    let size = vec2(WIDTH.min(screen.width() - 40.0), 52.0 + band_h + rows as f32 * ROW_H + foot_h);
    let rect = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, screen.min.y + (screen.height() * 0.12).max(40.0)), size);
    let at = Layout { film, rect, line: Rect::from_min_size(rect.min, vec2(size.x, 52.0)), band_h, foot_h };
    let words = Words::new(picker, &target, sync_dir.as_deref(), held.as_ref());
    let note = if reading {
        tl!("reading the folder…")
    } else if scanning {
        tl!("looking…")
    } else if picker.kind != Kind::All {
        tl!("nothing of this kind here. Ctrl+1 shows all.")
    } else {
        tl!("nothing here. Type / to browse, or Ctrl+B for the system dialog.")
    };
    let tally = if scanning { tlf!("{n} of {total}…", n = list.len(), total = total) } else { tlf!("{n} of {total}", n = list.len(), total = total) };
    let mut clicked: Option<usize> = None;
    let mut changed = false;
    let mut pressed: Option<&'static str> = None;
    egui::Area::new(egui::Id::unique("hyprcut-import")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let (_, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(110));
        p.rect_filled(rect, 0.0, pal.tile);
        p.rect_stroke(rect, 0.0, Stroke::new(2.0, pal.accent), StrokeKind::Outside);
        changed = at.query_line(ui, app, picker, &tally, &pal);
        let (folder, keys, kinds) = words.chips(!list.is_empty());
        let mut pen = Pen { ui, app, acts: &mut acts, pal: &pal };
        at.band(&mut pen, &folder);
        clicked = at.list(&mut pen, picker, &list, target.is_some(), note);
        pressed = at.footer(&mut pen, &words.place, &keys, &kinds);
    });
    match pressed {
        Some("go") => acts.push(Act::Go { place: false }),
        Some("place") => acts.push(Act::Go { place: true }),
        Some("mark") => acts.push(Act::Mark(None)),
        Some("all") => acts.push(Act::MarkAll),
        Some("none") => acts.push(Act::MarkNone),
        Some("native") => native = true,
        Some("close") => escape = true,
        _ => {}
    }

    if changed {
        picker.sel = 0;
    }
    if let Some(n) = clicked {
        picker.sel = n;
        acts.push(Act::Go { place: false });
    }
    if enter {
        acts.push(Act::Go { place });
    }
    if escape {
        close(&mut slot);
        return;
    }
    if native {
        close(&mut slot);
        drop(slot);
        let _ = app.file_dialog(ctx, if film { "file.open" } else { "file.import" }, &json!({"native": true}));
        return;
    }
    for a in acts {
        let Some(picker) = slot.as_mut() else { return };
        match act(picker, a) {
            Ok(Then::Stay) => {}
            Ok(then) => return finish(app, ctx, slot, then),
            Err(e) => app.ui.status = e,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str, secs: u64) -> Found {
        Found {
            path: path.into(),
            key: path.to_lowercase(),
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)),
            size: 0,
            dir: false,
        }
    }

    #[test]
    fn every_word_must_be_in_the_path_and_the_newest_comes_first() {
        let files = [f("/box/day1/Door-wide.MP4", 10), f("/box/day2/door-close.mp4", 30), f("/box/sound/creak.wav", 20)];
        let got: Vec<String> = narrow(&files, "DOOR mp4").into_iter().map(|x| x.path).collect();
        assert_eq!(got, ["/box/day2/door-close.mp4", "/box/day1/Door-wide.MP4"]);
        assert_eq!(narrow(&files, "").len(), 3);
        assert!(narrow(&files, "door wav").is_empty());
    }

    #[test]
    fn a_folder_inside_another_root_is_not_read_twice() {
        let media = ["/box/footage/day1/a.mp4".to_string(), "/box/footage/b.mp4".to_string(), "/sfx/c.wav".to_string()];
        let got = roots(Some("/box/film.fcproj"), &media, Some(Path::new("/home/x")));
        assert_eq!(got, [PathBuf::from("/box"), PathBuf::from("/sfx"), PathBuf::from("/home/x/Downloads")]);
        // a wider folder found later replaces the narrower ones
        let got = roots(None, &["/box/footage/day1/a.mp4".to_string(), "/box/b.mp4".to_string()], None);
        assert_eq!(got, [PathBuf::from("/box")]);
    }

    #[test]
    fn films_are_looked_for_on_the_drives_and_a_pasted_address_is_a_path() {
        let got = film_roots(
            &["/mnt/media/projects/cabin/hyprcut/c.fcproj".into()],
            Some("/home/x/lab/door.fcproj"),
            &[PathBuf::from("/mnt/media/projects")],
            Some(Path::new("/home/x")),
        );
        assert_eq!(got, [PathBuf::from("/mnt/media/projects"), PathBuf::from("/home/x")]);
        assert_eq!(pasted(" file:///mnt/media/a b.fcproj\n"), "/mnt/media/a b.fcproj");
        assert_eq!(pasted("'/mnt/x.fcproj'"), "/mnt/x.fcproj");
        // a file manager copies an address with its spaces and accents %-escaped
        assert_eq!(pasted("file:///mnt/media/Door%20wide%20%C3%A6.mp4"), "/mnt/media/Door wide æ.mp4");
        assert_eq!(pasted("/mnt/media/100%25 done.mp4"), "/mnt/media/100%25 done.mp4", "a plain path is taken as typed");
        assert_eq!(pasted("file:///mnt/50%zz.mp4"), "/mnt/50%zz.mp4", "a % that escapes nothing stays");
        assert!(wanted(Path::new("/a/Film.FCPROJ"), true) && !wanted(Path::new("/a/clip.mp4"), true));
    }

    /// The film picker looks in each drive's `projects` folder under `/mnt` and in every drive the
    /// desktop mounted under `/run/media/$USER`.
    #[test]
    fn films_are_looked_for_on_desktop_mounted_drives_too() {
        let tmp = std::env::temp_dir().join(format!("hc-drives-{}", std::process::id()));
        let (mnt, media) = (tmp.join("mnt"), tmp.join("run-media"));
        for dir in [mnt.join("big/projects"), mnt.join("bare"), media.join("USB STICK")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let mut got = drive_roots(&mnt, Some(&media));
        got.sort();
        assert_eq!(got, [mnt.join("big/projects"), media.join("USB STICK")]);
        assert_eq!(drive_roots(&mnt, Some(&tmp.join("nowhere"))), [mnt.join("big/projects")]);
        let _ = std::fs::remove_dir_all(tmp);
    }

    /// The status counts the files that came in, not the ones asked for, and names the ones that did not.
    #[test]
    fn a_half_failed_import_says_how_many_came_in_and_why_the_rest_did_not() {
        let half = imported(Ok(json!({"items": [7], "errors": ["/box/broken.mp4: not a film"]})), 2, false, false);
        assert!(half.contains("1 of 2 files") && half.contains("broken.mp4: not a film"), "{half}");
        let all = imported(Ok(json!({"items": [7, 8], "clips": [1, 2]})), 2, true, true);
        assert!(all.contains("2 files") && all.contains("timeline") && !all.contains(" of "), "{all}");
        assert_eq!(imported(Err("no".into()), 2, false, false), "no");
    }

    /// The quick import lists the cuts other editors write that File > Import from Another Editor
    /// reads on its worker, beside the footage; the film picker does not (File > Open reads films).
    #[test]
    fn the_quick_import_lists_cuts_from_other_editors() {
        for name in [
            "/box/cut.otio",
            "/box/Cut.FCPXML",
            "/box/rough.kdenlive",
            "/box/premiere.xml",
            "/box/a.prproj",
            "/box/door.mp4",
            "/box/reel.edl",
            "/box/mix.AAF",
            "/box/sound.omf",
        ] {
            assert!(wanted(Path::new(name), false), "{name} is listed for import");
        }
        assert!(!wanted(Path::new("/box/cut.otio"), true), "a film is opened, not a cut");
        assert!(!wanted(Path::new("/box/notes.txt"), false));
    }

    /// A slow listing of a folder the query has left does not replace the listing of the folder it
    /// is on now.
    #[test]
    fn only_the_latest_folder_listing_is_kept() {
        let mut l = Listing::default();
        let a = l.ask();
        let b = l.ask();
        l.answer(b, PathBuf::from("/b"), vec![f("/b/x.mp4", 1)]);
        l.answer(a, PathBuf::from("/a"), vec![f("/a/y.mp4", 1)]);
        assert_eq!(l.of(Path::new("/b")).map(<[Found]>::len), Some(1), "the folder on screen keeps its listing");
        assert!(l.of(Path::new("/a")).is_none(), "the late answer is dropped");
        let _ = l.ask();
        assert!(l.of(Path::new("/b")).is_none(), "a new ask waits for its own answer");
    }

    /// Marked files are imported in the order they were marked, not by name.
    #[test]
    fn marked_files_keep_the_order_they_were_marked_in() {
        let mut marked = Vec::new();
        for p in ["/b/zed.mp4", "/b/alpha.mp4", "/b/mid.mp4", "/b/alpha.mp4", "/b/alpha.mp4"] {
            toggle(&mut marked, p);
        }
        assert_eq!(marked, ["/b/zed.mp4", "/b/mid.mp4", "/b/alpha.mp4"], "unmarked and marked again goes last");
    }

    fn picker(list: Vec<Found>, browsing: Option<&str>) -> Picker {
        let mut p = Picker::new(Vec::new(), HashSet::new(), false, String::new(), Arc::default(), Arc::default());
        p.last = Arc::new(list);
        p.browsing = browsing.map(PathBuf::from);
        p
    }

    fn d(path: &str) -> Found {
        Found { dir: true, ..f(path, 0) }
    }

    /// Tab marks a folder too, and Enter then imports it with the files marked beside it, the
    /// folder as a folder (a bin, synced) and the file as a file.
    #[test]
    fn a_marked_folder_imports_with_the_marked_files() {
        let mut p = picker(vec![d("/films/cam/footage"), f("/films/cam/vo.wav", 1)], Some("/films/cam"));
        assert_eq!(act(&mut p, Act::Mark(None)), Ok(Then::Stay));
        assert_eq!(p.sel, 1, "the next row is chosen after a mark");
        assert_eq!(act(&mut p, Act::Mark(None)), Ok(Then::Stay));
        let Ok(Then::Import { paths, dirs, .. }) = act(&mut p, Act::Go { place: false }) else { panic!("marked rows import") };
        assert_eq!(paths, ["/films/cam/footage", "/films/cam/vo.wav"]);
        assert!(dirs.contains("/films/cam/footage") && !dirs.contains("/films/cam/vo.wav"));
        // with nothing marked, Enter on a folder walks into it
        let mut p = picker(vec![d("/films/cam/footage")], Some("/films/cam"));
        assert_eq!(act(&mut p, Act::Go { place: false }), Ok(Then::Browse("/films/cam/footage".into())));
    }

    /// The whole folder is the folder being browsed, then the film's own folder; with neither it
    /// says what to do instead of doing nothing.
    #[test]
    fn the_whole_folder_is_the_browsed_one_or_the_films() {
        let mut p = picker(vec![f("/films/cam/a.mp4", 1)], Some("/films/cam"));
        let Ok(Then::Import { paths, dirs, .. }) = act(&mut p, Act::Folder { path: None, place: false }) else { panic!("browsed folder imports") };
        assert_eq!(paths, ["/films/cam"]);
        assert!(dirs.contains("/films/cam"));
        p.browsing = None;
        p.film_dir = Some(PathBuf::from("/films/door"));
        assert!(matches!(act(&mut p, Act::Folder { path: None, place: false }), Ok(Then::Import { paths, .. }) if paths == ["/films/door"]));
        p.film_dir = None;
        assert!(act(&mut p, Act::Folder { path: None, place: false }).is_err(), "nothing to sync says so");
    }

    /// Mark All marks what is listed now: after typing, only the rows that are left; with one
    /// kind shown, only files of it (a folder would bring the other kinds along).
    #[test]
    fn mark_all_marks_only_what_the_narrowed_list_shows() {
        let all = [f("/c/door-wide.mp4", 1), f("/c/door.wav", 2), f("/c/sky.mp4", 3)];
        let mut p = picker(narrow(&all, "door"), Some("/c"));
        assert_eq!(act(&mut p, Act::MarkAll), Ok(Then::Stay));
        let mut got = p.marked.clone();
        got.sort();
        assert_eq!(got, ["/c/door-wide.mp4", "/c/door.wav"]);
        assert_eq!(act(&mut p, Act::MarkNone), Ok(Then::Stay));
        assert!(p.marked.is_empty());
        let mut p = picker(vec![d("/c/sub"), f("/c/door.wav", 2), f("/c/sky.mp4", 3)], Some("/c"));
        p.kind = Kind::Audio;
        let listed = p.last.clone();
        p.last = kinded(&mut p, &listed);
        assert_eq!(act(&mut p, Act::MarkAll), Ok(Then::Stay));
        assert_eq!(p.marked, ["/c/door.wav"]);
    }

    /// The commands reach the same choices, and a wrong kind is refused with the right words.
    #[test]
    fn the_choice_commands_name_their_choices() {
        assert_eq!(Act::of(cmd::KIND, &json!({"kind": "stills"})), Some(Ok(Act::Kind(Some(Kind::Stills)))));
        assert!(matches!(Act::of(cmd::KIND, &json!({"kind": "films"})), Some(Err(_))));
        assert_eq!(Act::of(cmd::GO, &json!({"place": true})), Some(Ok(Act::Go { place: true })));
        assert_eq!(Act::of("file.import", &json!({})), None);
    }

    #[test]
    fn a_query_that_starts_at_the_root_or_home_browses_a_folder() {
        assert_eq!(browse_target("/mnt/media/Fi", None), Some((PathBuf::from("/mnt/media"), "fi".into())));
        assert_eq!(browse_target("/mnt/", None), Some((PathBuf::from("/mnt"), String::new())));
        assert_eq!(browse_target("/", None), Some((PathBuf::from("/"), String::new())));
        assert_eq!(browse_target("~/Down", Some(Path::new("/home/x"))), Some((PathBuf::from("/home/x"), "down".into())));
        assert_eq!(browse_target("door wide", None), None);
    }
}
