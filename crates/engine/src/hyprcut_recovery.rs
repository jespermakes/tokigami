// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: recovery and auto-save edge cases (Jesper Makes fork, 19 Dec 2026, RE-13).
//!
//! - **A recovery folder is deleted only on a clear answer.** Stock treated a lock file it could
//!   not open, or a lock call that errored, as "the session is gone", and then deleted the folder
//!   when it could not see a snapshot in it (an I/O error looks like "no snapshot"). Here
//!   [`lock_state`] says stale, live or unknown, and a folder goes only when the lock is stale and
//!   the snapshot is plainly not there ([`may_delete`]).
//! - **The snapshot and its `session.json` agree.** They are two atomic writes; a crash between
//!   them left a new snapshot with the old meta (another film path after a Save As, say). The meta
//!   now carries the snapshot's FNV-1a ([`fingerprint`]); at recovery a snapshot whose bytes do
//!   not match its meta is recovered without a file path ([`trusted_path`]), so it can never be
//!   saved over the wrong film; he gives it one with Save As.
//! - **Each film keeps its own auto-save ring.** The ring was named by the file stem, so
//!   `cut.fcproj` and `cut.tokigami` in one folder rotated away each other's versions. A
//!   `.tokigami` names its ring `cut.tokigami` ([`ring_name`]); an `.fcproj` keeps the stock name.
//!
//! Hooks: `autosave.rs` (`scan_candidates`, `write_journal`, `auto_save`) and `commands.rs`
//! (`recover`, `auto_save_name`), one line each.

use std::fs::{self, File};
use std::io;
use std::path::Path;

/// What a recovery folder's lock says about the session that wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// No lock, or a lock nobody holds: that session is gone.
    Stale,
    /// Another running session holds it.
    Live,
    /// The lock could not be asked (an I/O error, or no locking on this file system).
    Unknown,
}

/// The state of the lock file at `lock`.
pub fn lock_state(lock: &Path) -> Lock {
    match File::options().read(true).write(true).open(lock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Lock::Stale,
        Err(_) => Lock::Unknown,
        Ok(f) => match f.try_lock() {
            Ok(()) => Lock::Stale,
            Err(fs::TryLockError::WouldBlock) => Lock::Live,
            Err(fs::TryLockError::Error(_)) => Lock::Unknown,
        },
    }
}

/// Whether a session is worth offering: its lock is not held by a running session.
pub fn offered(lock: Lock) -> bool {
    lock != Lock::Live
}

/// Whether the recovery folder whose lock says `lock` and whose snapshot is at `snapshot` may be
/// deleted as empty: only a stale lock and a snapshot that is plainly not there.
pub fn may_delete(lock: Lock, snapshot: &Path) -> bool {
    lock == Lock::Stale && fs::symlink_metadata(snapshot).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// FNV-1a, 64 bit, of a snapshot's bytes: stable across builds, so a newer build checks what an
/// older one wrote.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The film path a recovered snapshot may take: the meta's, when the meta was written for these
/// bytes (or is from a build before the fingerprint); `None` when the two disagree.
pub fn trusted_path(meta: &crate::autosave::JournalMeta, bytes: &[u8]) -> Option<String> {
    match meta.snapshot_fnv {
        Some(f) if f != fingerprint(bytes) || meta.bytes != bytes.len() => {
            log::warn!("recovery: the snapshot and its session.json disagree; recovered without a file path");
            None
        }
        _ => meta.project_path.clone(),
    }
}

/// The auto-save ring's name for the film at `path`: the stem for an `.fcproj` (stock), the stem
/// and extension for a `.tokigami`, so two films of one stem keep their own rings.
pub fn ring_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let tokigami = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(crate::hyprcut_format::EXT));
    Some(if tokigami && crate::hyprcut_export::on() { format!("{stem}.{}", crate::hyprcut_format::EXT) } else { stem })
}
