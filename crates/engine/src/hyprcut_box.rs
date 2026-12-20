// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: a film is one folder, its box (Jesper Makes fork, 19 Dec 2026).
//!
//! Everything that belongs to a film lands in the film's own folder, laid out the same way every
//! time:
//!
//! ```text
//! <place>/<Film name>/
//!   <Film name>.tokigami
//!   footage/
//!   sound/   vo/raw/  vo/cut/  music/  sfx/
//!   art/
//!   script/
//!   exports/   rough-cut/
//! ```
//!
//! Jesper's drives keep the older numbered layout (`1-footage`, `2-sound/vo/raw`, `3-art`,
//! `4-exports`, `5-notes`, the film in a `tokigami` or `hyprcut` folder). Those boxes are
//! recognised as they are and keep their folders ([`Layout::Numbered`]).
//!
//! **One function for every writer.** [`box_dir`] says which folder is the film's box, and
//! [`box_subdir`] where a [`Role`] goes in it. Record's takes and script, exports, the agent's
//! rough cut room, vocut's out folder and Gather all ask here; no feature puts a film path
//! together on its own.
//!
//! **Never a shared folder.** A film saved straight into a folder that is not a box (the home
//! folder, Documents, Videos, Desktop, Downloads, or a folder holding other films or unrelated
//! files) gets no box folders written there: [`check`] says [`Check::Shared`], and every writer
//! refuses and offers **Move Film into Its Own Folder** (`hyprcut.box.move`), which makes
//! `<folder>/<Film name>/` and saves the film there.
//!
//! **The drive is asked on a worker.** [`check`] lists a folder, so the window asks [`status`],
//! which answers from what was last found and asks a worker again when that is stale. A command
//! asks [`status_now`], which reads the drive through `hyprcut_save::off_thread` (HYPRCUT.md
//! rule 7: the UI thread itself never touches a drive).
//!
//! | command | changes | what it does |
//! |---|---|---|
//! | `hyprcut.box.state` | no | the open film's box, its layout, whether it is shared and why, and where each role goes |
//! | `hyprcut.box.move {"confirm"?}` | the film's file | without `confirm` says where the film would go; with it makes the folder, saves the film there and moves its backups. Not undoable |
//! | `hyprcut.box.gather {"confirm"?}` | links | copies every linked file from outside the box into it by role and relinks, one undo step; without `confirm` says what and how much |
//! | `hyprcut.box.relink {"pairs"}` | links | relinks `[[item, path], …]` as one undo step (Gather's last step in the window) |
//!
//! One hook: `commands.rs` adds [`commands`] to the list.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use filmcraft_project::{ItemId, MediaRef};
use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, bool_p};
use crate::hyprcut_bins::Role as BinRole;
use crate::{Result, Session};

pub const STATE: &str = "hyprcut.box.state";
pub const MOVE: &str = "hyprcut.box.move";
pub const GATHER: &str = "hyprcut.box.gather";
pub const RELINK: &str = "hyprcut.box.relink";

/// The folders a new film's box gets up front, so a stranger sees at once where things go.
pub const PLAIN_DIRS: [&str; 9] = ["footage", "sound/vo/raw", "sound/vo/cut", "sound/music", "sound/sfx", "art", "script", "exports", "exports/rough-cut"];

/// The top folders of a plain box: what may sit beside the film in a folder that is its box.
const PLAIN_TOP: [&str; 5] = ["footage", "sound", "art", "script", "exports"];

/// Folders Tokigami and its tools wrote at the top of a box before the film folder, and the stock
/// previews folder: they do not make a folder shared.
const OWN_TOP: [&str; 7] = ["roughcut", "vocut", "tokigami", "hyprcut", "FilmCraft Previews", "Tokigami Previews", "Auto-Save"];

/// A numbered box has at least one of these at its top.
const NUMBERED_TOP: [&str; 6] = ["1-footage", "1-script", "2-sound", "3-art", "4-exports", "5-notes"];

/// How long what [`check`] found is believed before a worker looks again.
const RECHECK: std::time::Duration = std::time::Duration::from_secs(20);

/// How a box is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// `footage/`, `sound/`, `art/`, `script/`, `exports/`.
    Plain,
    /// His drives: `1-footage/`, `2-sound/`, `3-art/`, `4-exports/`, `5-notes/`.
    Numbered,
}

/// What goes where in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Footage,
    /// Sound that is not voice-over, music or effects.
    Sound,
    /// Voice-over brought in from elsewhere.
    VoiceOver,
    /// Record's takes.
    VoRaw,
    /// vocut's out folder.
    VoCut,
    Music,
    SoundEffects,
    /// Stills, graphics, titles.
    Art,
    Script,
    Exports,
    /// The agent's rough cut room.
    RoughCut,
}

impl Role {
    /// Where the role goes in a box of `layout`, relative to the box.
    pub fn dir(self, layout: Layout) -> &'static str {
        match (layout, self) {
            (Layout::Plain, Role::Footage) => "footage",
            (Layout::Plain, Role::Sound) => "sound",
            (Layout::Plain, Role::VoiceOver) => "sound/vo",
            (Layout::Plain, Role::VoRaw) => "sound/vo/raw",
            (Layout::Plain, Role::VoCut) => "sound/vo/cut",
            (Layout::Plain, Role::Music) => "sound/music",
            (Layout::Plain, Role::SoundEffects) => "sound/sfx",
            (Layout::Plain, Role::Art) => "art",
            (Layout::Plain, Role::Script) => "script",
            (Layout::Plain, Role::Exports) => "exports",
            (Layout::Plain, Role::RoughCut) => "exports/rough-cut",
            (Layout::Numbered, Role::Footage) => "1-footage",
            (Layout::Numbered, Role::Sound) => "2-sound",
            (Layout::Numbered, Role::VoiceOver) => "2-sound/vo",
            (Layout::Numbered, Role::VoRaw) => "2-sound/vo/raw",
            (Layout::Numbered, Role::Music) => "2-sound/music",
            (Layout::Numbered, Role::SoundEffects) => "2-sound/sfx",
            (Layout::Numbered, Role::Art) => "3-art",
            (Layout::Numbered, Role::Exports) => "4-exports",
            // as before the film folder on his drives: these sit at the top of the box
            (Layout::Numbered, Role::Script) => "script",
            (Layout::Numbered, Role::VoCut) => "vocut",
            (Layout::Numbered, Role::RoughCut) => "roughcut",
        }
    }

    /// The box role of a media file's bin role (`hyprcut_bins::role`).
    pub fn of_bin(r: BinRole) -> Role {
        match r {
            BinRole::Footage => Role::Footage,
            BinRole::VoiceOver => Role::VoiceOver,
            BinRole::Music => Role::Music,
            BinRole::SoundEffects => Role::SoundEffects,
            BinRole::Graphics => Role::Art,
            BinRole::Sound => Role::Sound,
        }
    }

    pub const ALL: [Role; 11] = [
        Role::Footage,
        Role::Sound,
        Role::VoiceOver,
        Role::VoRaw,
        Role::VoCut,
        Role::Music,
        Role::SoundEffects,
        Role::Art,
        Role::Script,
        Role::Exports,
        Role::RoughCut,
    ];

    fn key(self) -> &'static str {
        match self {
            Role::Footage => "footage",
            Role::Sound => "sound",
            Role::VoiceOver => "voiceOver",
            Role::VoRaw => "voRaw",
            Role::VoCut => "voCut",
            Role::Music => "music",
            Role::SoundEffects => "soundEffects",
            Role::Art => "art",
            Role::Script => "script",
            Role::Exports => "exports",
            Role::RoughCut => "roughCut",
        }
    }
}

/// Why a folder is not a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shared {
    /// The home folder, or a folder above it.
    Home,
    /// One of the standard folders (Documents, Videos, Desktop, Downloads…): its name.
    Standard(String),
    /// Other films lie in it: one of their names.
    OtherFilm(String),
    /// Files that are not the film's lie in it: one of their names.
    Unrelated(String),
}

impl Shared {
    /// Says why, in words for the person.
    pub fn why(&self) -> String {
        match self {
            Shared::Home => "it is your home folder".to_string(),
            Shared::Standard(name) => format!("it is your {name} folder"),
            Shared::OtherFilm(name) => format!("another film lies in it ({name})"),
            Shared::Unrelated(name) => format!("other files lie in it ({name})"),
        }
    }
}

/// Whether the folder a film is in is its box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Box(Layout),
    Shared(Shared),
}

impl Check {
    pub fn is_box(&self) -> bool {
        matches!(self, Check::Box(_))
    }
}

// ------------------------------------------------------------------ pure

/// The film's box: the folder above `tokigami/` or `hyprcut/` when the film lives there, else the
/// film's folder. Pure: never asks the drive.
pub fn box_dir(project_path: &str) -> Option<PathBuf> {
    let dir = Path::new(project_path).parent()?;
    if dir.as_os_str().is_empty() {
        return None;
    }
    if dir.file_name().is_some_and(|n| n == "hyprcut" || n == "tokigami") {
        return dir.parent().map(Path::to_path_buf);
    }
    Some(dir.to_path_buf())
}

/// Where `role` goes in the box `film_box`, by the layout last found for it (plain until a worker
/// found the box numbered). Pure.
pub fn box_subdir(film_box: &Path, role: Role) -> PathBuf {
    film_box.join(role.dir(layout_known(film_box).unwrap_or(Layout::Plain)))
}

/// Where exports go by default: the box's `exports` folder once the film is known to sit in a box
/// (asked of a worker, never the drive here). None: the stock default (beside the film). Hook in
/// `export_tools::default_export_dir`.
pub fn export_dir(s: &Session) -> Option<PathBuf> {
    if !crate::hyprcut_export::on() {
        return None;
    }
    let path = s.path.as_deref()?;
    let film_box = box_dir(path)?;
    matches!(status(path), Some(Check::Box(_))).then(|| box_subdir(&film_box, Role::Exports))
}

/// Where Auto Save keeps the film's dated copies when the film lies in a shared folder: the data
/// folder's `Auto-Save`, never an `Auto-Save` folder in Documents. None: the stock place beside
/// the film. `on_worker`: the caller may read the drive (the auto-save thread) and asks it now;
/// else what a worker last found is used. Hooks in `autosave.rs` and `commands.rs`.
pub fn auto_save_dir(project_path: &Path, data_dir: &Path, on_worker: bool) -> Option<PathBuf> {
    if !crate::hyprcut_export::on() {
        return None;
    }
    let path = project_path.to_string_lossy();
    let c = if on_worker { fresh(&path).or_else(|| check(&path)) } else { status(&path) };
    matches!(c, Some(Check::Shared(_))).then(|| data_dir.join(filmcraft_format::autosave::AUTO_SAVE_DIR))
}

/// The film file's name in a box made for `name` (`<name>.tokigami`).
pub fn film_file(name: &str) -> String {
    format!("{name}.{}", crate::hyprcut_format::EXT)
}

/// The name of the film, from its file (`/a/Door/Door.tokigami` is "Door").
pub fn film_name(project_path: &str) -> String {
    let file = Path::new(project_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, _) = crate::hyprcut_format::split(&file);
    stem.to_string()
}

/// Whether `name` in a folder is the film `film_file` itself or one of its side files: its kept
/// versions (`~1`), its view, its reports, its schema backups.
fn is_film_side(name: &str, film_file: &str) -> bool {
    let (stem, _) = crate::hyprcut_format::split(film_file);
    name.starts_with(film_file) || name.starts_with(&format!("{stem} (schema v"))
}

/// Whether a file name is a film of any editor.
fn is_film(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    crate::hyprcut_format::is_film_ext(ext) || ["prproj", "kdenlive", "drp", "fcpbundle", "otio", "aaf"].contains(&ext)
}

/// What [`check`] decides from what lies in the folder. `names`: the entries of `dir` (`true`
/// for a folder). `standard`: the standard folders (home first) as (path, name).
fn judge(dir: &Path, film_file: &str, via_sub: Option<&str>, names: &[(String, bool)], standard: &[(PathBuf, String)]) -> Check {
    if let Some((home, _)) = standard.first()
        && (dir == home || home.starts_with(dir))
    {
        return Check::Shared(Shared::Home);
    }
    if let Some((_, name)) = standard.iter().skip(1).find(|(p, _)| p == dir) {
        return Check::Shared(Shared::Standard(name.clone()));
    }
    // after the standard folders: Record wrote `2-sound` into Documents before the film folder
    if names.iter().any(|(n, is_dir)| *is_dir && NUMBERED_TOP.contains(&n.as_str())) {
        return Check::Box(Layout::Numbered);
    }
    let mut other_film = None;
    let mut unrelated = None;
    for (name, is_dir) in names {
        if name.starts_with('.') || via_sub == Some(name.as_str()) {
            continue;
        }
        if via_sub.is_none() && is_film_side(name, film_file) {
            continue;
        }
        if *is_dir && (PLAIN_TOP.contains(&name.as_str()) || OWN_TOP.contains(&name.as_str())) {
            continue;
        }
        if is_film(name) {
            other_film.get_or_insert_with(|| name.clone());
        } else {
            unrelated.get_or_insert_with(|| name.clone());
        }
    }
    match (other_film, unrelated) {
        (Some(f), _) => Check::Shared(Shared::OtherFilm(f)),
        (None, Some(u)) => Check::Shared(Shared::Unrelated(u)),
        (None, None) => Check::Box(Layout::Plain),
    }
}

// ------------------------------------------------------------------ the drive

/// The home folder and the standard folders in it, as the system names them. Reads the drive
/// (`user-dirs.dirs`): on a worker.
fn standard_dirs() -> Vec<(PathBuf, String)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(home) = dirs::home_dir() else { return Vec::new() };
        let mut v = vec![(home.clone(), String::new())];
        let known = [
            (dirs::document_dir(), "Documents"),
            (dirs::video_dir(), "Videos"),
            (dirs::desktop_dir(), "Desktop"),
            (dirs::download_dir(), "Downloads"),
            (dirs::audio_dir(), "Music"),
            (dirs::picture_dir(), "Pictures"),
            (dirs::public_dir(), "Public"),
            (dirs::template_dir(), "Templates"),
        ];
        for (dir, name) in known {
            v.push((dir.unwrap_or_else(|| home.join(name)), name.to_string()));
            // the English name is a standard folder too when the system named it otherwise
            if !v.iter().any(|(p, _)| *p == home.join(name)) {
                v.push((home.join(name), name.to_string()));
            }
        }
        v
    }
    #[cfg(target_arch = "wasm32")]
    Vec::new()
}

/// Whether the folder the film `project_path` is in is its box, and how it is laid out. Lists the
/// folder: on a worker, never on the UI thread. Remembers the answer for [`status`].
pub fn check(project_path: &str) -> Option<Check> {
    let film_box = box_dir(project_path)?;
    let film_file = Path::new(project_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let sub = Path::new(project_path).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned());
    let via_sub = sub.filter(|n| n == "tokigami" || n == "hyprcut");
    // a folder that cannot be read (gone, or no permission) is not known to be a box
    let Ok(rd) = std::fs::read_dir(&film_box) else {
        remember(project_path, None);
        return None;
    };
    let names: Vec<(String, bool)> = rd.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.file_type().is_ok_and(|t| t.is_dir()))).collect();
    let c = judge(&film_box, &film_file, via_sub.as_deref(), &names, &standard_dirs());
    learn(project_path, &film_box, &c);
    Some(c)
}

struct Known {
    /// None: looked, and the folder could not be read
    check: Option<Check>,
    at: web_time::Instant,
}

static KNOWN: Mutex<Option<HashMap<String, Known>>> = Mutex::new(None);
static LAYOUTS: Mutex<Option<HashMap<PathBuf, Layout>>> = Mutex::new(None);
static ASKING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn remember(project_path: &str, c: Option<Check>) {
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(project_path.to_string(), Known { check: c, at: web_time::Instant::now() });
}

fn learn(project_path: &str, film_box: &Path, c: &Check) {
    remember(project_path, Some(c.clone()));
    if let Check::Box(layout) = c {
        LAYOUTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(film_box.to_path_buf(), *layout);
    }
}

/// The layout last found for the box `film_box` (None: not looked yet, or not a box).
pub fn layout_known(film_box: &Path) -> Option<Layout> {
    LAYOUTS.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|m| m.get(film_box).copied())
}

/// How the folder `film_box` is laid out, found on the drive and remembered for [`box_subdir`]:
/// numbered when one of his numbered folders is at its top. Reads the drive: on a worker, or
/// through `hyprcut_save::off_thread`.
pub fn probe_layout(film_box: &Path) -> Layout {
    let layout = if NUMBERED_TOP.iter().any(|d| film_box.join(d).is_dir()) { Layout::Numbered } else { Layout::Plain };
    LAYOUTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(film_box.to_path_buf(), layout);
    layout
}

/// Forget what was found for the film `project_path`, so the next look asks the drive.
pub fn forget(project_path: &str) {
    if let Some(m) = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        m.remove(project_path);
    }
}

/// Some while the last look is recent, holding what it found (None: the folder could not be read).
fn looked(project_path: &str) -> Option<Option<Check>> {
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.as_ref()?.get(project_path).filter(|k| k.at.elapsed() < RECHECK).map(|k| k.check.clone())
}

fn fresh(project_path: &str) -> Option<Check> {
    looked(project_path).flatten()
}

fn last(project_path: &str) -> Option<Check> {
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.as_ref()?.get(project_path).and_then(|k| k.check.clone())
}

/// For the window: what was last found for the film (None: not looked yet, or its folder could not
/// be read). Asks a worker again when that is stale; never touches the drive itself.
pub fn status(project_path: &str) -> Option<Check> {
    if looked(project_path).is_none() {
        let mut asking = ASKING.lock().unwrap_or_else(PoisonError::into_inner);
        let set = asking.get_or_insert_with(HashSet::new);
        if set.insert(project_path.to_string()) {
            let p = project_path.to_string();
            let spawned = std::thread::Builder::new().name("hyprcut-box-check".into()).spawn(move || {
                let _ = check(&p);
                if let Some(s) = ASKING.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
                    s.remove(&p);
                }
            });
            if spawned.is_err() {
                set.remove(project_path);
            }
        }
    }
    last(project_path)
}

/// For the window: whether the film is known to sit in a box (false while a worker looks, and
/// for a shared folder). Writers that run on their own (the "show how" card) wait for this.
pub fn known_box(project_path: &str) -> bool {
    matches!(status(project_path), Some(Check::Box(_)))
}

/// For a command: whether the film's folder is its box, asking the drive off the UI thread when
/// what was found is stale.
pub fn status_now(project_path: &str) -> Option<Check> {
    if let Some(c) = fresh(project_path) {
        return Some(c);
    }
    crate::hyprcut_save::off_thread(|| check(project_path))
}

/// The open film's box when the film is in one; an error that says why and offers the move when
/// it is in a shared folder, or when it is not saved. Every writer of a film asks this first.
pub fn writable_box(s: &Session, cmd: &str) -> Result<PathBuf> {
    let path = s.path.as_deref().ok_or_else(|| bad(cmd, "save the film first: everything it makes goes in its folder"))?;
    let film_box = box_dir(path).ok_or_else(|| bad(cmd, "save the film first: everything it makes goes in its folder"))?;
    match status_now(path) {
        Some(Check::Shared(why)) => Err(bad(cmd, shared_words(&film_box, &why))),
        _ => Ok(film_box),
    }
}

/// For a page's state: null while the film is in a box (or not known yet), else
/// `{"folder", "why", "words"}`. Never touches the drive.
pub fn shared_state(project_path: Option<&str>) -> Value {
    let Some(path) = project_path else { return Value::Null };
    let (Some(Check::Shared(why)), Some(folder)) = (status(path), box_dir(path)) else { return Value::Null };
    json!({"folder": folder, "why": why.why(), "words": shared_words(&folder, &why)})
}

/// What a writer says when the film lies in a shared folder.
pub fn shared_words(folder: &Path, why: &Shared) -> String {
    format!(
        "this film is not in a folder of its own ({folder}: {why}), so Tokigami writes nothing there. Move Film into Its Own Folder (Ctrl+Alt+Shift+F) makes one",
        folder = folder.display(),
        why = why.why()
    )
}

/// A file in `dir` named `name`, or `stem-2.ext`, `stem-3.ext`… when that is taken.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem}-{n}{ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Makes the box of a new film called `name` in `place`, with every folder of [`PLAIN_DIRS`], and
/// copies `script` (when given) into its `script` folder. Answers the film's path, which
/// `file.newProject` then writes. A folder of that name that holds anything already is refused.
/// Reads and writes the drive: off the UI thread.
pub fn make_new(place: &Path, name: &str, script: Option<&Path>) -> std::result::Result<PathBuf, String> {
    let dir = place.join(name);
    if let Ok(rd) = std::fs::read_dir(&dir)
        && rd.flatten().any(|e| !e.file_name().to_string_lossy().starts_with('.'))
    {
        return Err(format!("{dir} is already there and holds files: pick another name or place", dir = dir.display()));
    }
    for sub in PLAIN_DIRS {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| format!("{}: {e}", dir.join(sub).display()))?;
    }
    if let Some(src) = script {
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "script.md".into());
        let to = free_name(&dir.join("script"), &name);
        std::fs::copy(src, &to).map_err(|e| format!("{}: {e}", src.display()))?;
    }
    let film = dir.join(film_file(name));
    learn(&film.to_string_lossy(), &dir, &Check::Box(Layout::Plain));
    Ok(film)
}

/// `file.newProject {"path", "box": true, "script"?}` (the New Project form with the skin on):
/// `path` is `<place>/<name>/<name>.tokigami`; the box `<place>/<name>/` is made with its folders
/// (and the script copied in) before the film is written. Without `box` nothing happens.
pub fn make_for_new(p: &Value, path: &str) -> Result<()> {
    if !bool_p(p, "box").unwrap_or(false) {
        return Ok(());
    }
    let film = Path::new(path);
    let dir = film.parent().ok_or_else(|| bad("file.newProject", "`path` needs a folder"))?;
    let (Some(place), Some(name)) = (dir.parent(), dir.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return Err(bad("file.newProject", "`path` needs a place and a film folder"));
    };
    let script = crate::commands::str_p(p, "script").filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let made = crate::hyprcut_save::off_thread(|| make_new(place, &name, script.as_deref())).map_err(|e| bad("file.newProject", e))?;
    if made != film {
        return Err(bad("file.newProject", format!("the film file in a new box is {}", made.display())));
    }
    Ok(())
}

/// Where new films go by default: a `Tokigami` folder in the Videos folder. Reads the system's
/// list of standard folders (a small local file).
pub fn default_place() -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    return dirs::video_dir().or_else(|| dirs::home_dir().map(|h| h.join("Videos"))).map(|v| v.join("Tokigami"));
    #[cfg(target_arch = "wasm32")]
    None
}

/// Where Move puts the film `project_path`: `<folder>/<Film name>/<file>`, or `<Film name>-2/`…
/// when a folder of that name holds files already. Reads the drive.
pub fn move_target(project_path: &str) -> Option<PathBuf> {
    let folder = box_dir(project_path)?;
    let file = Path::new(project_path).file_name()?.to_string_lossy().into_owned();
    let name = film_name(project_path);
    let empty = |d: &Path| std::fs::read_dir(d).map_or(true, |mut rd| rd.next().is_none());
    let dir = std::iter::once(folder.join(&name)).chain((2..100).map(|n| folder.join(format!("{name}-{n}")))).find(|d| empty(d))?;
    Some(dir.join(file))
}

/// The side files of the film `project_path` that Move takes along (kept versions, schema
/// backups, reports), as (from, to) for a film moving to `to_film`. Reads the drive.
fn side_files(project_path: &str, to_film: &Path) -> Vec<(PathBuf, PathBuf)> {
    let from = Path::new(project_path);
    let (Some(dir), Some(file), Some(to_dir), Some(to_file)) = (from.parent(), from.file_name(), to_film.parent(), to_film.file_name()) else {
        return Vec::new();
    };
    let (file, to_file) = (file.to_string_lossy().into_owned(), to_file.to_string_lossy().into_owned());
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| *n != file && is_film_side(n, &file))
        .map(|n| (dir.join(&n), to_dir.join(n.replacen(&file, &to_file, 1))))
        .collect()
}

fn from_dir_of(path: &str) -> PathBuf {
    Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default()
}

// ------------------------------------------------------------------ gather

/// One file Gather copies.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Copy {
    pub item: u64,
    pub from: String,
    /// The folder it goes to in the box.
    pub to_dir: String,
    pub bytes: u64,
}

/// What Gather would copy: every linked file of the film that lies outside its box, each to the
/// folder of its role. Pure (sizes are filled by [`sizes`]).
pub fn plan(s: &Session, film_box: &Path) -> Vec<Copy> {
    let pr = &s.project;
    let mut on: HashMap<ItemId, Vec<&str>> = HashMap::new();
    for q in pr.sequences().filter_map(|i| i.as_sequence()) {
        for t in &q.audio_tracks {
            for it in &t.items {
                on.entry(it.item).or_default().push(t.name.as_str());
            }
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, item) in &pr.items {
        let Some(m) = item.as_media() else { continue };
        let MediaRef::File { path } = &m.media else { continue };
        let Ok(file) = s.media.follow(path) else { continue };
        if Path::new(&file).starts_with(film_box) || !seen.insert(file.clone()) {
            continue;
        }
        let role = Role::of_bin(crate::hyprcut_bins::role(m.info.kind, &file, on.get(id).map_or(&[][..], Vec::as_slice)));
        // one folder below the role's, named after the folder it came from: two cameras' cards stay apart
        let from_dir = Path::new(&file).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let role_dir = box_subdir(film_box, role);
        // `music/theme.wav` goes to `sound/music/`, not `sound/music/music/`
        let same = role_dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&from_dir));
        let to_dir = if same || from_dir.is_empty() { role_dir } else { role_dir.join(from_dir) };
        out.push(Copy { item: id.0, from: file, to_dir: to_dir.to_string_lossy().into_owned(), bytes: 0 });
    }
    out.sort_by(|a, b| a.from.cmp(&b.from));
    out
}

/// Fills in each copy's size; a file that is not there is dropped (it cannot be copied). Reads
/// the drive: on a worker.
pub fn sizes(plan: Vec<Copy>) -> (Vec<Copy>, Vec<String>) {
    let mut missing = Vec::new();
    let kept = plan
        .into_iter()
        .filter_map(|mut c| match std::fs::metadata(&c.from) {
            Ok(m) if m.is_file() => {
                c.bytes = m.len();
                Some(c)
            }
            _ => {
                missing.push(c.from);
                None
            }
        })
        .collect();
    (kept, missing)
}

/// How a running Gather stands, shared with the window.
#[derive(Debug, Default)]
pub struct Progress {
    pub done_bytes: AtomicU64,
    pub total_bytes: AtomicU64,
    pub done_files: AtomicU64,
    pub cancel: AtomicBool,
}

/// What a copy run did: (item, the copy's path) for each file copied, and the files it could not.
#[derive(Debug, Default)]
pub struct Copied {
    pub pairs: Vec<(u64, String)>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

/// Copies every file of `plan` into its folder, never over a file that is there (`-2`), and stops
/// between blocks when `progress.cancel` is set (the file it was copying is removed). Reads and
/// writes the drive: on a worker.
pub fn copy_all(plan: &[Copy], progress: &Progress) -> Copied {
    progress.total_bytes.store(plan.iter().map(|c| c.bytes).sum(), Ordering::Relaxed);
    let mut out = Copied::default();
    for c in plan {
        if progress.cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        match copy_one(c, progress) {
            Ok(Some(to)) => {
                out.pairs.push((c.item, to));
                progress.done_files.fetch_add(1, Ordering::Relaxed);
            }
            Ok(None) => {
                out.cancelled = true;
                break;
            }
            Err(e) => out.failed.push((c.from.clone(), e)),
        }
    }
    out
}

fn copy_one(c: &Copy, progress: &Progress) -> std::result::Result<Option<String>, String> {
    use std::io::{Read as _, Write as _};
    let dir = Path::new(&c.to_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = Path::new(&c.from).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut src = std::fs::File::open(&c.from).map_err(|e| format!("{}: {e}", c.from))?;
    // `create_new`: a file that appears in between is never overwritten
    let (to, mut dst) = (0..8)
        .find_map(|_| {
            let to = free_name(dir, &name);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
                Ok(f) => Some(Ok((to, f))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(format!("{}: {e}", to.display()))),
            }
        })
        .unwrap_or_else(|| Err(format!("{}: no free name for {name}", dir.display())))?;
    let mut buf = vec![0u8; 4 << 20];
    let failed = |to: &Path, e: String| {
        let _ = std::fs::remove_file(to);
        e
    };
    loop {
        if progress.cancel.load(Ordering::Relaxed) {
            drop(dst);
            let _ = std::fs::remove_file(&to);
            return Ok(None);
        }
        let n = src.read(&mut buf).map_err(|e| failed(&to, format!("{}: {e}", c.from)))?;
        if n == 0 {
            break;
        }
        dst.write_all(buf.get(..n).unwrap_or_default()).map_err(|e| failed(&to, format!("{}: {e}", to.display())))?;
        progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
    dst.sync_all().map_err(|e| failed(&to, format!("{}: {e}", to.display())))?;
    Ok(Some(to.to_string_lossy().into_owned()))
}

/// Bytes as the person reads them: "812 KB", "3.4 GB".
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u + 1 < UNITS.len() {
        v /= 1000.0;
        u += 1;
    }
    let unit = UNITS.get(u).copied().unwrap_or("B");
    if u == 0 || v >= 100.0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") }
}

// ------------------------------------------------------------------ commands

fn spec(
    id: &'static str,
    label: &'static str,
    menu: &'static [&'static str],
    key: Option<&'static str>,
    params: &'static str,
    journal: bool,
    run: fn(&mut Session, &Value) -> Result<Value>,
) -> CommandSpec {
    CommandSpec { id, label, menu, shortcut: key, params, enabled: always, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(STATE, "Film Folder", &[], None, "{}", false, state),
        spec(MOVE, "Move Film into Its Own Folder", &["File"], Some("Cmd+Alt+Shift+F"), r#"{"confirm":bool?}"#, true, move_film),
        spec(GATHER, "Gather into Film Folder", &["File"], Some("Cmd+Alt+Shift+G"), r#"{"confirm":bool?}"#, true, gather),
        spec(RELINK, "Relink Gathered Files", &[], None, r#"{"pairs":[[item,path]]}"#, true, relink),
    ]
}

fn check_json(c: Option<&Check>) -> Value {
    match c {
        Some(Check::Box(layout)) => json!({"isBox": true, "layout": layout}),
        Some(Check::Shared(why)) => json!({"isBox": false, "why": why.why()}),
        None => json!({"isBox": Value::Null}),
    }
}

fn state(s: &mut Session, _p: &Value) -> Result<Value> {
    let Some(path) = s.path.clone() else { return Ok(json!({"saved": false})) };
    let Some(film_box) = box_dir(&path) else { return Ok(json!({"saved": false})) };
    let c = status_now(&path);
    let roles: serde_json::Map<String, Value> = Role::ALL.iter().map(|r| (r.key().to_string(), json!(box_subdir(&film_box, *r)))).collect();
    let mut out = json!({"saved": true, "film": path, "box": film_box, "roles": roles});
    if let (Some(o), Value::Object(c)) = (out.as_object_mut(), check_json(c.as_ref())) {
        o.extend(c);
    }
    Ok(out)
}

/// Move Film into Its Own Folder: Save As into `<folder>/<Film name>/`, then the side files move
/// along and the old file goes. Not undoable, so it answers a plan first and moves only with
/// `confirm`.
fn move_film(s: &mut Session, p: &Value) -> Result<Value> {
    let path = s.path.clone().ok_or_else(|| bad(MOVE, "save the film first"))?;
    if let Some(Check::Box(_)) = status_now(&path) {
        return Err(bad(MOVE, "this film is already in a folder of its own"));
    }
    let target = crate::hyprcut_save::off_thread(|| move_target(&path)).ok_or_else(|| bad(MOVE, "no free folder name for this film"))?;
    let to = target.to_string_lossy().into_owned();
    if !bool_p(p, "confirm").unwrap_or(false) {
        return Ok(json!({"from": path, "to": to, "undoable": false, "moved": false}));
    }
    let dir = target.parent().map(Path::to_path_buf).ok_or_else(|| bad(MOVE, "no folder"))?;
    crate::hyprcut_save::off_thread(|| std::fs::create_dir_all(&dir)).map_err(|e| bad(MOVE, format!("{}: {e}", dir.display())))?;
    s.execute("file.saveAs", json!({"path": to}))?;
    crate::hyprcut_save::wait(s);
    let _ = crate::hyprcut_save::poll(s);
    if s.path.as_deref() != Some(to.as_str()) {
        return Err(bad(MOVE, format!("the film could not be saved in {dir}; it is still at {path}", dir = dir.display())));
    }
    let (from, moved_to) = (path.clone(), target.clone());
    let side = crate::hyprcut_save::off_thread(move || {
        let side = side_files(&from, &moved_to);
        let mut moved = Vec::new();
        for (a, b) in &side {
            if !b.exists() && std::fs::rename(a, b).is_ok() {
                moved.push(b.to_string_lossy().into_owned());
            }
        }
        // its Auto Save copies beside it come along too (`Auto-Save/<film file>-<date>…`)
        let old_auto = from_dir_of(&from).join(filmcraft_format::autosave::AUTO_SAVE_DIR);
        let new_auto = from_dir_of(&moved_to.to_string_lossy()).join(filmcraft_format::autosave::AUTO_SAVE_DIR);
        let file = Path::new(&from).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Ok(rd) = std::fs::read_dir(&old_auto) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if !file.is_empty()
                    && n.starts_with(&file)
                    && std::fs::create_dir_all(&new_auto).is_ok()
                    && !new_auto.join(&n).exists()
                    && std::fs::rename(e.path(), new_auto.join(&n)).is_ok()
                {
                    moved.push(new_auto.join(&n).to_string_lossy().into_owned());
                }
            }
            let _ = std::fs::remove_dir(&old_auto); // only when it is empty now
        }
        // the film is written at its new place, which Save As proved: the old file goes
        let _ = std::fs::remove_file(&from);
        moved
    });
    forget(&path);
    forget(&to);
    learn(&to, &dir, &Check::Box(Layout::Plain));
    s.toast(format!("The film now lives in its own folder: {dir}", dir = dir.display()));
    Ok(json!({"from": path, "to": to, "undoable": false, "moved": true, "sideFiles": side}))
}

/// Gather into Film Folder, run in place (the CLI, a headless session, a test). In the window
/// the same command runs as a background job (`hyprcut_box` in the UI crate).
fn gather(s: &mut Session, p: &Value) -> Result<Value> {
    let film_box = writable_box(s, GATHER)?;
    let (plan, missing) = {
        let plan = plan(s, &film_box);
        crate::hyprcut_save::off_thread(move || sizes(plan))
    };
    let bytes: u64 = plan.iter().map(|c| c.bytes).sum();
    let summary = json!({"box": film_box, "files": plan.len(), "bytes": bytes, "size": size_text(bytes), "missing": missing, "copies": plan});
    if !bool_p(p, "confirm").unwrap_or(false) || plan.is_empty() {
        return Ok(summary);
    }
    let progress = Progress::default();
    let copied = crate::hyprcut_save::off_thread(|| copy_all(&plan, &progress));
    let pairs: Vec<Value> = copied.pairs.iter().map(|(i, p)| json!([i, p])).collect();
    let relinked = relink(s, &json!({"pairs": pairs}))?;
    Ok(json!({"box": film_box, "copied": copied.pairs.len(), "bytes": progress.done_bytes.load(Ordering::Relaxed),
              "failed": copied.failed.iter().map(|(f, e)| json!({"file": f, "why": e})).collect::<Vec<_>>(),
              "cancelled": copied.cancelled, "relinked": relinked["relinked"], "notRelinked": relinked["failed"]}))
}

/// Relinks each item to its copy in the box, as one undo step.
fn relink(s: &mut Session, p: &Value) -> Result<Value> {
    let pairs: Vec<(u64, String)> = p
        .get("pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(RELINK, "need `pairs`: [[item, path], …]"))?
        .iter()
        .filter_map(|v| Some((v.get(0)?.as_u64()?, v.get(1)?.as_str()?.to_string())))
        .collect();
    let mut relinked = Vec::new();
    let mut failed = Vec::new();
    s.one_undo_step("Gather into Film Folder", |s| {
        for (item, path) in &pairs {
            // a copy named `-2` is the same file: every other check still applies
            match s.execute("media.relink", json!({"item": item, "path": path, "relinkOthers": false, "match": {"fileName": false}})) {
                Ok(_) => relinked.push(*item),
                Err(e) => failed.push(json!({"item": item, "path": path, "why": e.to_string()})),
            }
        }
    });
    Ok(json!({"relinked": relinked, "failed": failed}))
}

#[cfg(test)]
#[path = "hyprcut_box_tests.rs"]
mod tests;
