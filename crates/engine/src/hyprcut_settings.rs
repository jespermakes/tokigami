// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the small settings files in the data folder (Jesper Makes fork, FAT-04,
//! 19 Dec 2026).
//!
//! Two jobs, so no module of ours writes a setting its own way:
//!
//! - **Names.** Builds before 19 Dec 2026 called these files `hyprcut-…`; they are `tokigami-…`
//!   now ([`RENAMED`]). At start, [`move_old`] copies each old file to its new name, from the data
//!   folder itself or, when an old `hyprcut` data folder still stands beside it, from there. The
//!   old file is never removed or changed, so an older build started again still finds its own
//!   settings. A file already under the new name always wins. If a copy fails, [`read`] still
//!   reads the old name, so a setting he made is never lost; the first write then makes the new
//!   file.
//! - **Writing.** [`keep`] writes a file whole or not at all (a temp file renamed over it,
//!   `filmcraft_format::atomic_write`) on one writer thread, so a click in a panel never waits on
//!   the disk and a crash mid-write never leaves an empty file. [`flush`] waits for the queue; the
//!   quit path calls it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

/// Every settings file of ours, as `(name before 19 Dec 2026, name now)`.
pub const RENAMED: &[(&str, &str)] = &[
    ("hyprcut-kits.json", KITS),
    ("hyprcut-looks.json", LOOKS),
    ("hyprcut-fix-choices.json", FIX_CHOICES),
    ("hyprcut-premiere-folders.json", PREMIERE_FOLDERS),
    ("hyprcut-agent.json", AGENT),
    ("hyprcut-look", LOOK),
    ("hyprcut-timeline", TIMELINE),
    ("hyprcut-record-tab", RECORD_TAB),
    ("hyprcut-busy-seal", BUSY_SEAL),
    ("hyprcut-start-steps", START_STEPS),
    ("hyprcut-defaults", DEFAULTS),
];

/// Kits home (`hyprcut_bins`).
pub const KITS: &str = "tokigami-kits.json";
/// Looks of one's own (`hyprcut_colorfix`).
pub const LOOKS: &str = "tokigami-looks.json";
/// The choices each fix was last run with (`hyprcut_fix_choices`).
pub const FIX_CHOICES: &str = "tokigami-fix-choices.json";
/// Where a Premiere project's media was found (`hyprcut_relink`).
pub const PREMIERE_FOLDERS: &str = "tokigami-premiere-folders.json";
/// The agent and model picked in the agent panel.
pub const AGENT: &str = "tokigami-agent.json";
/// Tokigami's look or Omarchy's.
pub const LOOK: &str = "tokigami-look";
/// The timeline's colour scheme.
pub const TIMELINE: &str = "tokigami-timeline";
/// Whether the Record tab shows.
pub const RECORD_TAB: &str = "tokigami-record-tab";
/// The busy mark's setting (the file keeps the seal's name).
pub const BUSY_SEAL: &str = "tokigami-busy-seal";
/// Start's steps, open or folded.
pub const START_STEPS: &str = "tokigami-start-steps";
/// Defaults already given once (media scaling).
pub const DEFAULTS: &str = "tokigami-defaults";
/// The load log. A log, not a setting: it starts fresh under the new name.
pub const LOAD_LOG: &str = "tokigami-load.log";

/// The name a settings file had before 19 Dec 2026.
fn old_name(name: &str) -> Option<&'static str> {
    RENAMED.iter().find(|(_, new)| *new == name).map(|(old, _)| *old)
}

/// What [`move_old`] did with one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Copied from this old file.
    Copied(PathBuf),
    /// The copy failed; the old file is still read under its old name.
    Failed(PathBuf, String),
}

/// Copies each old settings file to its new name in `dir`, the data folder this session uses.
/// The old file comes from `dir` itself, else from `old_dir` (the old `hyprcut` data folder, when
/// it still stands as a folder of its own). A file already under its new name is left alone, and no
/// old file is ever removed or changed. Asks the drive: call it at start, before the window opens.
pub fn move_old(dir: &Path, old_dir: Option<&Path>) -> Vec<(&'static str, Moved)> {
    let mut done = Vec::new();
    for (old, new) in RENAMED {
        let target = dir.join(new);
        if std::fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        let Some(from) = std::iter::once(dir).chain(old_dir).map(|d| d.join(old)).find(|f| f.is_file()) else { continue };
        let moved = match std::fs::read(&from).and_then(|bytes| write(&target, &bytes)) {
            Ok(()) => Moved::Copied(from),
            Err(e) => Moved::Failed(from, e.to_string()),
        };
        done.push((*new, moved));
    }
    done
}

/// [`move_old`], with one log line per file.
pub fn move_old_logged(dir: &Path, old_dir: Option<&Path>) {
    for (new, moved) in move_old(dir, old_dir) {
        match moved {
            Moved::Copied(from) => log::info!("settings: copied {} to {}", from.display(), dir.join(new).display()),
            Moved::Failed(from, why) => log::warn!("settings: could not copy {} to {new}: {why}; the old file is read until the next save", from.display()),
        }
    }
}

/// The settings file `name` in `dir`: its bytes under the new name, else under its old name (a copy
/// at start that failed), else the error of the new name.
pub fn read(dir: &Path, name: &str) -> std::io::Result<Vec<u8>> {
    match std::fs::read(dir.join(name)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match old_name(name) {
            Some(old) => std::fs::read(dir.join(old)).map_err(|_| e),
            None => Err(e),
        },
        other => other,
    }
}

/// [`read`] as text; empty when there is none.
pub fn read_text(dir: &Path, name: &str) -> String {
    read(dir, name).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}

/// Writes `bytes` to `path` whole (a temp file renamed over it), making its folder.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    filmcraft_format::atomic_write(path, bytes)
}

/// Writes queued and not yet on disk, for [`flush`].
static QUEUED: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// The one writer thread: the newest bytes of each file win, written one at a time.
fn writer() -> Option<Sender<(PathBuf, Vec<u8>)>> {
    static TX: OnceLock<Option<Mutex<Sender<(PathBuf, Vec<u8>)>>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<(PathBuf, Vec<u8>)>();
        std::thread::Builder::new()
            .name("tokigami-settings".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let mut batch = vec![first];
                    batch.extend(rx.try_iter());
                    let n = batch.len();
                    let mut newest: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
                    for (f, bytes) in batch {
                        newest.insert(f, bytes);
                    }
                    for (f, bytes) in newest {
                        if let Err(e) = write(&f, &bytes) {
                            log::warn!("settings: {} was not kept: {e}", f.display());
                        }
                    }
                    let (count, cv) = &QUEUED;
                    let mut c = count.lock().unwrap_or_else(PoisonError::into_inner);
                    *c = c.saturating_sub(n);
                    cv.notify_all();
                }
            })
            .ok()
            .map(|_| Mutex::new(tx))
    })
    .as_ref()
    .and_then(|m| m.lock().ok().map(|tx| tx.clone()))
}

/// Keeps `bytes` in `path` on the writer thread (a failed write is logged). With no writer thread
/// (it could not start) it is written here and now.
pub fn keep(path: PathBuf, bytes: Vec<u8>) {
    let Some(tx) = writer() else {
        if let Err(e) = write(&path, &bytes) {
            log::warn!("settings: {} was not kept: {e}", path.display());
        }
        return;
    };
    *QUEUED.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    if let Err(e) = tx.send((path, bytes)) {
        let mut c = QUEUED.0.lock().unwrap_or_else(PoisonError::into_inner);
        *c = c.saturating_sub(1);
        drop(c);
        let (path, bytes) = e.0;
        if let Err(e) = write(&path, &bytes) {
            log::warn!("settings: {} was not kept: {e}", path.display());
        }
    }
}

/// Waits (at most `max`) until every queued write is on disk; false when it timed out.
pub fn flush(max: std::time::Duration) -> bool {
    let (count, cv) = &QUEUED;
    let c = count.lock().unwrap_or_else(PoisonError::into_inner);
    let (c, _) = cv.wait_timeout_while(c, max, |c| *c > 0).unwrap_or_else(PoisonError::into_inner);
    *c == 0
}

#[cfg(test)]
#[path = "hyprcut_settings_tests.rs"]
mod tests;
