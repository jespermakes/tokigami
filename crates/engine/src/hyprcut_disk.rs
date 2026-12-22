// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the open film and its file on disk never overwrite each other unseen (improvement
//! spec RE-04, our design notes on lost work, 18 Dec 2026).
//!
//! Before: a save checked only its own revision. A `filmcraft-cli --save` run (the agent's
//! `hc file`) that edited the film while the editor had it open was wiped by the editor's next
//! save, and the editor and the CLI did not share a lock.
//!
//! Now this process remembers, per film path, a fingerprint of what the file held when it last
//! read it (open, through `project_import::read`) or wrote it (every film write goes through
//! `hyprcut_save::locked`). Right before a film write, under the path's lock, the file on disk is
//! read and compared: a different fingerprint means someone else wrote it, and the write is
//! refused with [`CHANGED`] in its error. The fingerprint is a hash of the whole file, not a size
//! and a time: a coarse or wrong clock on a network drive can neither raise a false alarm nor hide
//! a change. A path this process never read or wrote (a new Save As target) has no fingerprint
//! and is written as before.
//!
//! The write also holds the OS lock the CLI takes (the hidden `.<film>.lock` beside the film,
//! `apps/filmcraft-cli/src/project_lock.rs`) when a CLI run has made one, so a CLI run and a save
//! never interleave: the save waits for the run, then finds its change and refuses. The window
//! never makes that file itself (no new file beside his films); the CLI's own save goes through
//! the same check, so it refuses to write over a film the window saved after the run read it.
//!
//! Every check and lock runs on the thread that writes: the save worker for the window's saves.
//! The fingerprint taken at open hashes bytes already in memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

/// The words a refused write's error starts with (the save card knows the refusal by them).
pub const CHANGED: &str = "the film's file changed on disk since Tokigami last read or saved it";

/// A fast fingerprint of a whole file: a multiply-xorshift over 8-byte words and the length.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0x243f_6a88_85a3_08d3 ^ (bytes.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut mix = |w: u64| {
        h = (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^= h >> 29;
    };
    let (words, tail) = bytes.as_chunks::<8>();
    for w in words {
        mix(u64::from_le_bytes(*w));
    }
    let mut last = [0u8; 8];
    last[..tail.len()].copy_from_slice(tail);
    mix(u64::from_le_bytes(last) ^ ((tail.len() as u64) << 56));
    h
}

fn known() -> std::sync::MutexGuard<'static, HashMap<String, u64>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    KNOWN.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// The file at `path` holds `bytes` as this process last saw it (read at open, or written).
pub fn seen(path: &str, bytes: &[u8]) {
    seen_print(path, fingerprint(bytes));
}

/// [`seen`], with the bytes' [`fingerprint`] taken already (a prefetch takes it on its worker).
pub fn seen_print(path: &str, print: u64) {
    known().insert(path.to_string(), print);
}

/// Forget what this process saw of `path`: its next write goes over whatever is there (Keep Mine
/// on the save card).
pub fn forget(path: &str) {
    known().remove(path);
}

/// Whether the file at `path` still holds what this process last saw. Reads the file: call it on
/// the thread that writes. `Err` carries the refusal; a path never seen, or a file that is gone,
/// passes (nothing there to lose).
pub fn check(path: &str) -> std::io::Result<()> {
    let Some(expected) = known().get(path).copied() else { return Ok(()) };
    match std::fs::read(path) {
        Ok(now) if fingerprint(&now) != expected => Err(std::io::Error::other(format!(
            "{CHANGED}: another program (or an agent's command line edit) saved it. Nothing was written, so that change is still there. Keep Mine saves over it, Take Theirs opens the file as it is now, Save As keeps both"
        ))),
        _ => Ok(()),
    }
}

/// The OS lock file the CLI takes for `project` (`project_lock.rs`: `.<name>.lock` beside the
/// film, the name cut at 200 bytes, a link locked by the file it points to).
pub fn lock_path(project: &Path) -> PathBuf {
    let project = if std::fs::symlink_metadata(project).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf())
    } else {
        project.to_path_buf()
    };
    let name = project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    project.with_file_name(format!(".{}.lock", &name[..name.floor_char_boundary(200)]))
}

static CALLER_LOCKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The command line tool holds the film's OS lock itself for the whole run (`project_lock::for_save`):
/// a second lock on the same file from this process would wait on itself, so [`os_lock`] takes none.
pub fn caller_holds_locks() {
    CALLER_LOCKS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Hold the CLI's OS lock on `path` while the guard lives. `None` when there is no lock to take
/// (no CLI run ever made the lock file, the folder is read-only, or the file system has no locks):
/// the write goes on, as the CLI's does.
/// A CLI run holds the lock for as long as it runs; after a minute the write goes on without it
/// (the fingerprint check still guards the file).
pub fn os_lock(path: &str) -> Option<std::fs::File> {
    // only beside a film that is already there: a new Save As target needs no lock file
    if CALLER_LOCKS.load(std::sync::atomic::Ordering::Relaxed) || !Path::new(path).is_file() {
        return None;
    }
    // never made here: the window leaves no new file beside his films. Once a CLI run has made
    // it, both take it; before that, the fingerprint check alone guards the film
    let file = std::fs::File::options().read(true).write(true).open(lock_path(Path::new(path))).ok()?;
    let deadline = web_time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(std::fs::TryLockError::WouldBlock) if web_time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_changed_after_it_was_seen_is_refused_and_a_new_one_is_not() {
        let dir = std::env::temp_dir().join(format!("tk-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let film = dir.join("film.tokigami");
        let path = film.to_string_lossy().into_owned();
        assert!(check(&path).is_ok(), "never seen");
        std::fs::write(&film, b"mine").unwrap();
        seen(&path, b"mine");
        assert!(check(&path).is_ok(), "as it was seen");
        std::fs::write(&film, b"theirs").unwrap();
        let e = check(&path).unwrap_err().to_string();
        assert!(e.starts_with(CHANGED), "{e}");
        forget(&path);
        assert!(check(&path).is_ok(), "Keep Mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_lock_file_is_the_one_the_cli_takes() {
        assert_eq!(lock_path(Path::new("/mnt/a/cabin.tokigami")), PathBuf::from("/mnt/a/.cabin.tokigami.lock"));
    }
}
