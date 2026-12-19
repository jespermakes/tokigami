// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: a `.tokigami` film keeps its view out of the film (Jesper Makes fork, 18 Dec 2026, AF-4).
//!
//! Stock FilmCraft writes what is open (the sequence tabs, each sequence's zoom, scroll and track
//! heights, each playhead, the script tabs: [`ProjectView`]) into the film file beside the
//! project. So moving the playhead and saving changed the film, and an agent or `git diff`
//! reading the film saw view noise. For a `.tokigami` the view goes to a small file of its own in
//! Tokigami's data folder instead, keyed by the film's path:
//! `<data>/film-views/<stem>-<hash of the path>.json`.
//!
//! **Why the data folder, not beside the film.** His films live on network drives. A file beside
//! the film would be a second write over the network on every save, a stray file in his drive
//! folders, and a read of the drive on open (the window must never touch a drive on its own
//! thread). A film in a read-only folder could not keep a view beside it at all. The data folder
//! is on the machine's own disk and always writable. What is lost: the view does not follow a
//! film that is moved or renamed outside the editor, and each machine keeps its own (both are
//! harmless: the film opens at the default view, as a fresh film does).
//!
//! **The rules.**
//! - Only a process that knows the window's data folder moves a view out: the window itself (its
//!   persistence runs in the data folder it was started with, `--data-dir` included), or a command
//!   line tool given `--data-dir` ([`use_folder`]; `hc file` passes the window's). Call that a
//!   process with side files.
//! - Save of a `.tokigami` with side files ([`store`]): the view goes to the side file, and only
//!   when that write worked is it left out of the film. A failed side-file write keeps it in the
//!   film, as stock.
//! - Save of a `.tokigami` without side files (a headless save with no `--data-dir`:
//!   `tokigami-cli --save`, `sheet --apply`, an in-process agent): the view stays where the film
//!   had it. Opened with a view inside, the view is written back inside; opened without one (its
//!   view is in the window's side file, which this process cannot see), the film is saved with no
//!   view and no side file is touched, so the window still finds its own. No headless save ever
//!   moves a view to a folder the window does not read, or writes a default view over it.
//! - Open of a `.tokigami` ([`opened`]): a view inside the film wins (it was written by a build
//!   without side files: FilmCraft, the rollback build, a headless save, or a save whose side-file
//!   write failed, so it is the newer one); else the side file, when there are side files; else
//!   nothing, and the film opens at the default view. A side file that is missing, unreadable, for
//!   another path, or not a view counts as none.
//! - `.fcproj` films, folder projects, `HYPRCUT_SKIN=off` and the web build are stock: the view
//!   is always written inside.
//!
//! Panel layout is not part of this: it never was in the film (workspaces live in preferences).
//!
//! Hooks: `hyprcut_save` asks [`plan`] for a save on the worker and writes the side file after the
//! film (RE-10: bound to the film it wrote, never for a failed write); `commands.rs::write_project`
//! calls [`store`] on the stock path; `commands.rs::install_loaded` and `recover` call
//! [`opened`]; `Session::hyprcut_view` remembers where the open film kept its view.

use std::path::{Path, PathBuf};

use filmcraft_project::ProjectView;
use serde::{Deserialize, Serialize};

use crate::Session;

/// The side files' folder inside the data folder.
pub const FOLDER: &str = "film-views";
/// The `format` a side file carries.
pub const FORMAT: &str = "tokigami.view";
/// The side file version this build writes and reads.
pub const VERSION: u32 = 1;
/// Largest side file read (1 MiB): a view is a few hundred bytes.
const MAX_BYTES: u64 = 1 << 20;

#[derive(Serialize, Deserialize)]
struct SideFile {
    format: String,
    version: u32,
    /// The film this view belongs to, as the key was made from it.
    film: String,
    view: ProjectView,
}

/// Where the open film's view came from, kept on the session (`Session::hyprcut_view`).
#[derive(Debug, Default, Clone, Copy)]
pub struct Opened {
    /// The film that was opened held its view inside.
    pub inside: bool,
}

/// Where views go in this process.
#[derive(Debug, Clone, PartialEq)]
enum Mode {
    /// Stock: the view is written inside every film (skin off, the web).
    Stock,
    /// Side files in this data folder (the window, or a tool told the window's folder).
    Side(PathBuf),
    /// Headless with no data folder of the window: a view stays where the film had it.
    Headless,
}

/// The data folder a command line tool was given (`--data-dir`), so its saves use the window's
/// side files. Set once at start ([`use_folder`]).
static TOOL_FOLDER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// A headless process (the command line tool) was given the window's data folder (its
/// `--data-dir`): its saves and opens use the side files there. None, or a relative folder, keeps
/// the headless rules.
pub fn use_folder(dir: Option<&str>) {
    if let Some(dir) = dir.map(PathBuf::from).filter(|d| d.is_absolute()) {
        let _ = TOOL_FOLDER.set(dir);
    }
}

#[cfg(test)]
thread_local! {
    /// Tests choose the mode; the default is stock.
    static TEST_MODE: std::cell::RefCell<Mode> = const { std::cell::RefCell::new(Mode::Stock) };
}

/// Use `dir` as the data folder for side files on this thread (tests only). `None` is stock.
#[cfg(test)]
pub fn set_test_dir(dir: Option<PathBuf>) {
    TEST_MODE.with(|d| *d.borrow_mut() = dir.map_or(Mode::Stock, Mode::Side));
}

/// Act as a headless process without the window's data folder on this thread (tests only).
#[cfg(test)]
pub fn set_test_headless() {
    TEST_MODE.with(|d| *d.borrow_mut() = Mode::Headless);
}

/// Whether `path` is a film whose view lives in a side file: a `.tokigami`, in any case.
pub fn applies_to(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(crate::hyprcut_format::EXT))
}

/// Where views go for this session: stock when the skin is off or on the web; the window's data
/// folder (its persistence, started with `--data-dir` when one was given); a folder the tool was
/// given; else headless. Never a drive: the data folder is on the machine's own disk.
fn mode(s: &Session) -> Mode {
    #[cfg(test)]
    {
        let _ = s;
        TEST_MODE.with(|d| d.borrow().clone())
    }
    #[cfg(not(test))]
    {
        if cfg!(target_arch = "wasm32") || !filmcraft_time::hyprcut_app::ours() {
            return Mode::Stock;
        }
        match s.persistence.as_ref().map(|p| p.data_dir.clone()).or_else(|| TOOL_FOLDER.get().cloned()) {
            Some(dir) => Mode::Side(dir),
            None => Mode::Headless,
        }
    }
}

/// The key a film's path is stored under: the path made absolute by the working folder, never
/// resolved on the drive (that would touch it).
fn key(film: &str) -> String {
    std::path::absolute(film).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| film.to_string())
}

/// FNV-1a, 64 bit: stable across builds and platforms, unlike the standard hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Where the view of the film at `film` is kept, inside the data folder `data`.
pub fn side_file(data: &Path, film: &str) -> PathBuf {
    let key = key(film);
    let stem: String = Path::new(&key)
        .file_stem()
        .map(|s| s.to_string_lossy().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(40).collect())
        .unwrap_or_default();
    data.join(FOLDER).join(format!("{stem}-{:016x}.json", fnv1a(key.as_bytes())))
}

/// Write the view of the film at `film` into the data folder `data`.
pub fn write(data: &Path, film: &str, view: &ProjectView) -> std::io::Result<()> {
    let side = SideFile { format: FORMAT.into(), version: VERSION, film: key(film), view: view.clone() };
    let bytes = serde_json::to_vec_pretty(&side).map_err(std::io::Error::other)?;
    let path = side_file(data, film);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        filmcraft_format::atomic_write(&path, &bytes)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, bytes);
        Err(std::io::Error::other("no side files on the web"))
    }
}

/// The view kept for the film at `film` in the data folder `data`, when there is a sound one.
pub fn read(data: &Path, film: &str) -> Option<ProjectView> {
    let path = side_file(data, film);
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(&path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            log::warn!("{}: view file over {MAX_BYTES} bytes, ignored", path.display());
            return None;
        }
        match serde_json::from_slice::<SideFile>(&bytes) {
            Ok(side) if side.format == FORMAT && side.version == VERSION && side.film == key(film) => Some(side.view),
            Ok(_) => {
                log::warn!("{}: view file is for another film or version, ignored", path.display());
                None
            }
            Err(e) => {
                log::warn!("{}: view file unreadable ({e}), ignored", path.display());
                None
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, MAX_BYTES);
        None
    }
}

/// Save hook: the view to write into the film at `path`. For a `.tokigami` with side files, the
/// view goes to its side file, and `None` (leave it out of the film) comes back once that worked;
/// a failed side-file write gets `Some(view)`. A headless `.tokigami` save keeps the view where the
/// film had it: inside when it was opened with one, else out (the window's side file holds it).
/// Every other film gets `Some(view)`: stock.
pub fn store<'a>(s: &Session, path: &str, view: &'a ProjectView) -> Option<&'a ProjectView> {
    if !applies_to(path) {
        return Some(view);
    }
    match mode(s) {
        Mode::Stock => Some(view),
        Mode::Headless => s.hyprcut_view.inside.then_some(view),
        Mode::Side(data) => match write(&data, path, view) {
            Ok(()) => None,
            Err(e) => {
                log::warn!("{path}: could not keep the view beside the film in {} ({e}); it stays in the film", data.display());
                Some(view)
            }
        },
    }
}

/// Where a save's view goes, decided on the UI thread (the mode is per thread in tests) for the
/// worker that writes the film ([`crate::hyprcut_save`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Inside the film (stock: an `.fcproj`, no side files, or a headless save of a film opened
    /// with its view inside).
    Inside,
    /// Left out of the film and written nowhere: a headless save of a film whose view is in the
    /// window's side file.
    Out,
    /// Beside the film in this data folder, written after the film, once the film is written.
    /// The worker puts it inside instead when the side files' folder cannot be made.
    Side(PathBuf),
}

/// The [`Plan`] for a save of the film at `path`, as [`store`] decides it.
pub fn plan(s: &Session, path: &str) -> Plan {
    if !applies_to(path) {
        return Plan::Inside;
    }
    match mode(s) {
        Mode::Stock => Plan::Inside,
        Mode::Headless if s.hyprcut_view.inside => Plan::Inside,
        Mode::Headless => Plan::Out,
        Mode::Side(data) => Plan::Side(data),
    }
}

/// Make the side files' folder in the data folder `data`, so a view can be written there once the
/// film is (an error: the view stays in the film).
pub fn prepare(data: &Path) -> std::io::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::create_dir_all(data.join(FOLDER))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = data;
        Err(std::io::Error::other("no side files on the web"))
    }
}

/// B9: the window quits with its film clean. A view change (playhead, zoom, tabs) never makes the
/// film unsaved, so without this the view he left was lost unless he saved first. When the film's
/// view lives in a side file here (a `.tokigami`, side files on, no view inside the film) and it
/// moved since, the side file takes it now. The side file is on the machine's own disk, never a
/// drive. True when it was written.
pub fn keep_at_quit(s: &Session) -> bool {
    if s.is_dirty() || s.hyprcut_view.inside {
        return false; // unsaved: the save prompt decides; inside: the view in the film wins at open
    }
    let Some(path) = s.path.as_deref() else { return false };
    let Plan::Side(data) = plan(s, path) else { return false };
    let view = s.project_view();
    if read(&data, path).as_ref() == Some(&view) {
        return false;
    }
    match prepare(&data).and_then(|()| write(&data, path, &view)) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("{path}: the view was not kept at quit in {} ({e})", data.display());
            false
        }
    }
}

/// Open hook: the view to restore for the film at `path`, given the one found inside it. Records
/// on the session whether the film held its view inside.
pub fn opened(s: &mut Session, path: &str, inside: Option<ProjectView>) -> Option<ProjectView> {
    s.hyprcut_view.inside = inside.is_some();
    if inside.is_some() || !applies_to(path) {
        return inside;
    }
    match mode(s) {
        Mode::Side(data) => read(&data, path),
        Mode::Stock | Mode::Headless => None,
    }
}

#[cfg(test)]
#[path = "hyprcut_view_tests.rs"]
mod tests;
