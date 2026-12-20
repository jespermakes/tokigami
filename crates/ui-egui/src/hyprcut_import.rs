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
use crate::hyprcut::Tokens;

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

/// A file's size for the picker: a project of a few KB shows in KB, never as "0 MB".
fn size_text(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    let mb = kb / 1024.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else if bytes >= 1024 {
        format!("{kb:.0} KB")
    } else {
        format!("{bytes} B")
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
    start(roots, media.into_iter().collect(), false, String::new())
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
        *slot = Some(Picker {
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
        });
    }
    true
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
    }
}

/// Import `paths`; with `place` also put them on the timeline at the playhead, on free tracks.
fn import(app: &mut FilmcraftApp, ctx: &egui::Context, paths: &[String], place: bool) {
    let bin = app.import_bin().0;
    // a Premiere project is read on a worker, its footage found (hyprcut_premiere.rs)
    let (premiere, paths): (Vec<String>, Vec<String>) = paths.iter().cloned().partition(|p| filmcraft_engine::hyprcut_relink::is_premiere(p));
    for p in &premiere {
        if let Err(e) = crate::hyprcut_premiere::start_import(app, p, Some(bin)) {
            app.ui.status = e;
        }
    }
    // a cut from another editor goes the way File > Import from Another Editor sends it: the worker
    let (cuts, paths): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| crate::hyprcut_interchange::on_worker(p));
    for p in &cuts {
        if let Err(e) = crate::menus::invoke(app, ctx, filmcraft_engine::hyprcut_interchange::IMPORT, json!({"path": p, "bin": bin})) {
            app.ui.status = e;
        }
    }
    if paths.is_empty() {
        return;
    }
    let paths = paths.as_slice();
    let placed = place && app.session.active_sequence().is_some();
    let cmd = if placed { "edit.pasteMedia" } else { "file.import" };
    let n = paths.len();
    // the drive is asked on a worker first (hyprcut_import_ahead); the status says what came of it
    crate::hyprcut_import_ahead::execute(app, cmd, json!({"paths": paths, "bin": bin}), move |app, r| app.ui.status = imported(r, n, place, placed));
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

/// Draw the picker when it is open. Called once a frame, after the panels.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Ok(mut slot) = PICKER.lock() else { return };
    let Some(picker) = slot.as_mut() else { return };
    let pal = crate::hyprcut::palette();
    let screen = ctx.content_rect();

    // keys first, so the text field never sees the ones that steer the list
    let key = |k: egui::Key, m: egui::Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
    let escape = key(egui::Key::Escape, egui::Modifiers::NONE);
    let place = key(egui::Key::Enter, egui::Modifiers::SHIFT);
    let enter = place || key(egui::Key::Enter, egui::Modifiers::NONE);
    let film = picker.film;
    let tab = key(egui::Key::Tab, egui::Modifiers::NONE) && !film;
    let native = key(egui::Key::B, egui::Modifiers::COMMAND);
    let step = i64::from(key(egui::Key::ArrowDown, egui::Modifiers::NONE)) - i64::from(key(egui::Key::ArrowUp, egui::Modifiers::NONE))
        + ROWS as i64 * (i64::from(key(egui::Key::PageDown, egui::Modifiers::NONE)) - i64::from(key(egui::Key::PageUp, egui::Modifiers::NONE)));

    let query = pasted(&picker.query);
    let target = browse_target(&query, home().as_deref());
    let scanning = picker.scanning.load(Ordering::Relaxed);
    let (list, total) = view(picker, ctx, &query, target.as_ref());
    let reading = target.as_ref().is_some_and(|(dir, _)| picker.listed.lock().map_or(true, |l| l.of(dir).is_none()));
    let scanning = scanning || reading;
    picker.sel = (picker.sel as i64 + step).clamp(0, list.len().saturating_sub(1) as i64) as usize;
    if scanning {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }

    let rows = list.len().clamp(1, ROWS);
    let size = vec2(WIDTH.min(screen.width() - 40.0), 52.0 + rows as f32 * ROW_H + 58.0);
    let rect = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, screen.min.y + (screen.height() * 0.16).max(40.0)), size);
    let mut clicked: Option<usize> = None;
    let mut changed = false;
    egui::Area::new(egui::Id::unique("hyprcut-import")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let (_, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(110));
        p.rect_filled(rect, 0.0, pal.tile);
        p.rect_stroke(rect, 0.0, Stroke::new(2.0, pal.accent), StrokeKind::Outside);

        // the query line
        let line = Rect::from_min_size(rect.min, vec2(size.x, 52.0));
        p.text(pos2(line.min.x + 18.0, line.center().y), Align2::LEFT_CENTER, if film { "open" } else { "import" }, Tokens::ui(13.0), pal.accent);
        let field = Rect::from_min_max(pos2(line.min.x + 84.0, line.min.y + 12.0), pos2(line.max.x - 150.0, line.max.y - 12.0));
        let edit = egui::TextEdit::singleline(&mut picker.query)
            .id(egui::Id::unique("hyprcut-import-query"))
            .frame(egui::Frame::NONE)
            .font(Tokens::ui(15.0))
            .text_color(pal.text)
            .hint_text(if film { tl!("type to narrow, paste a path, or / to browse a folder") } else { tl!("type to narrow, or / to browse a folder") })
            .desired_width(field.width());
        let resp = ui.put(field, edit);
        app.auto.add("import.query", field, if film { "Open" } else { "Import" });
        if std::mem::take(&mut picker.focus) || !resp.has_focus() {
            resp.request_focus();
        }
        changed = resp.changed();
        let tally = if scanning { tlf!("{n} of {total}…", n = list.len(), total = total) } else { tlf!("{n} of {total}", n = list.len(), total = total) };
        p.text(pos2(line.max.x - 18.0, line.center().y), Align2::RIGHT_CENTER, tally, Tokens::ui(12.0), pal.dim);
        p.line_segment([line.left_bottom(), line.right_bottom()], Stroke::new(1.0, pal.raise));

        // the list, scrolled so the chosen row stays in view
        let first = picker.sel.saturating_sub(ROWS - 1);
        let now = SystemTime::now();
        if list.is_empty() {
            let note = if reading {
                tl!("reading the folder…")
            } else if scanning {
                tl!("looking…")
            } else {
                tl!("nothing here. Type / to browse, or Ctrl+B for the system dialog.")
            };
            p.text(pos2(rect.min.x + 18.0, line.max.y + ROW_H / 2.0), Align2::LEFT_CENTER, note, Tokens::ui(13.0), pal.soft);
        }
        for (n, f) in list.iter().enumerate().skip(first).take(ROWS) {
            let r = Rect::from_min_size(pos2(rect.min.x, line.max.y + (n - first) as f32 * ROW_H), vec2(size.x, ROW_H));
            let hit = ui.interact(r, egui::Id::unique(("hyprcut-import-row", n)), Sense::click());
            app.auto.add(&format!("import.row.{n}"), r, &f.path);
            if hit.clicked() {
                clicked = Some(n);
            }
            let chosen = n == picker.sel;
            if chosen || hit.hovered() {
                p.rect_filled(r, 0.0, if chosen { pal.sel } else { pal.raise });
            }
            if picker.marked.contains(&f.path) {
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
            let folder = path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = picker
                .roots
                .iter()
                .find_map(|root| root.parent().and_then(|up| Path::new(&folder).strip_prefix(up).ok()))
                .map_or(folder.clone(), |s| s.to_string_lossy().into_owned());
            clip.text(pos2(r.min.x + 30.0 + name_w, r.center().y), Align2::LEFT_CENTER, folder, Tokens::ui(11.5), pal.dim);
            let right = if known {
                tl!("in film").to_string()
            } else if f.dir {
                String::new()
            } else {
                let when = f.modified.and_then(|t| now.duration_since(t).ok()).map_or_else(String::new, |d| age(d.as_secs()));
                format!("{when} · {}", size_text(f.size))
            };
            p.text(pos2(r.max.x - 18.0, r.center().y), Align2::RIGHT_CENTER, right, Tokens::ui(11.5), pal.dim);
        }

        // the keys
        let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 58.0), rect.max);
        p.line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, pal.raise));
        let marked = if picker.marked.is_empty() { String::new() } else { tlf!("{n} marked · ", n = picker.marked.len()) };
        let keys = if film {
            tl!("enter open the film · ctrl+b system dialog · esc close").to_string()
        } else {
            format!("{marked}{}", tl!("enter import · shift+enter import and place at playhead · tab mark several · ctrl+b system dialog · esc close"))
        };
        // where the list comes from, so a missing file is no mystery
        let place = match &target {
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
        p.with_clip_rect(foot).text(pos2(foot.min.x + 18.0, foot.min.y + 17.0), Align2::LEFT_CENTER, place, Tokens::ui(11.5), pal.soft);
        p.with_clip_rect(foot).text(pos2(foot.min.x + 18.0, foot.max.y - 17.0), Align2::LEFT_CENTER, keys, Tokens::ui(11.5), pal.dim);
    });

    if changed {
        picker.sel = 0;
    }
    if let Some(n) = clicked {
        picker.sel = n;
    }
    let current = list.get(picker.sel).cloned();
    if tab && let Some(f) = current.as_ref().filter(|f| !f.dir) {
        toggle(&mut picker.marked, &f.path);
        picker.sel = (picker.sel + 1).min(list.len().saturating_sub(1));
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
    if enter || clicked.is_some() {
        if let Some(f) = current.as_ref().filter(|f| f.dir && picker.marked.is_empty()) {
            picker.query = format!("{}/", f.path);
            picker.sel = 0;
            picker.focus = true;
            if let Some(mut state) = egui::TextEdit::load_state(ctx, egui::Id::unique("hyprcut-import-query")) {
                let end = egui::text::CCursor::new(picker.query.chars().count());
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ctx, egui::Id::unique("hyprcut-import-query"));
            }
            return;
        }
        let paths: Vec<String> = if picker.marked.is_empty() { current.into_iter().map(|f| f.path).collect() } else { picker.marked.clone() };
        if paths.is_empty() {
            return;
        }
        close(&mut slot);
        drop(slot);
        match paths.first().filter(|_| film) {
            Some(path) => crate::hyprcut_home::open_recent(app, ctx, path),
            None => import(app, ctx, &paths, place),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picker showed a 60 KB Premiere project as "0 MB".
    #[test]
    fn a_small_project_shows_its_size_not_zero() {
        let small = size_text(60_251);
        assert!(small.ends_with("KB") && !small.starts_with('0'), "{small}");
        assert!(size_text(5 * 1_048_576).ends_with("MB"));
    }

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

    #[test]
    fn a_query_that_starts_at_the_root_or_home_browses_a_folder() {
        assert_eq!(browse_target("/mnt/media/Fi", None), Some((PathBuf::from("/mnt/media"), "fi".into())));
        assert_eq!(browse_target("/mnt/", None), Some((PathBuf::from("/mnt"), String::new())));
        assert_eq!(browse_target("/", None), Some((PathBuf::from("/"), String::new())));
        assert_eq!(browse_target("~/Down", Some(Path::new("/home/x"))), Some((PathBuf::from("/home/x"), "down".into())));
        assert_eq!(browse_target("door wide", None), None);
    }
}
