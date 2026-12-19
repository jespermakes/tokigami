// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut (Jesper Makes fork): what the timeline's waveforms already worked out (SP-03, 19 Dec
//! 2026).
//!
//! Upstream's `peaks_for` asks the media pool for the clip's source and audio path and builds its
//! scan identity (two `format!("{:?}")` and record clones) before it looks at its cache: for every
//! visible audio clip, every frame. With a proxy missing that lookup went to the drive each time.
//! Here the answer for a clip is kept with the [`Stamp`] it was worked out under, and the lookup is
//! made again only when the stamp moves: an edit (the project), or the pool opening, letting go or
//! failing a source or proxy ([`filmcraft_engine::media_pool::MediaPool::hyprcut_stamp`]).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError};

/// Everything the waveform lookup of a clip depends on: the session's revision and project
/// snapshot, and the pool's own stamp.
pub type Stamp = (u64, usize, (u64, u64, bool));

/// The stamp of `app` now. Reads no drive.
pub fn stamp(app: &crate::FilmcraftApp) -> Stamp {
    (app.session.revision, Arc::as_ptr(&app.session.project).addr(), app.session.media.hyprcut_stamp())
}

/// What the lookup found for a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Its shown peaks are its file's.
    Shown,
    /// Its scan failed on this file and is settled: nothing to show, nothing to submit.
    Settled,
}

/// Each key's [`Seen`], with the stamp it holds for.
pub struct Checked<K> {
    seen: Mutex<HashMap<K, (Stamp, Seen)>>,
}

impl<K> Default for Checked<K> {
    fn default() -> Self {
        Self { seen: Mutex::new(HashMap::new()) }
    }
}

impl<K: Hash + Eq> Checked<K> {
    /// What was found for `key` under `stamp`, if it was looked up under it.
    pub fn get(&self, key: &K, stamp: Stamp) -> Option<Seen> {
        if !crate::hyprcut::enabled() {
            return None;
        }
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).get(key).filter(|(at, _)| *at == stamp).map(|(_, s)| *s)
    }

    /// `key`'s lookup under `stamp` found `seen`.
    pub fn note(&self, key: K, stamp: Stamp, seen: Seen) {
        if crate::hyprcut::enabled() {
            self.seen.lock().unwrap_or_else(PoisonError::into_inner).insert(key, (stamp, seen));
        }
    }

    /// Forget everything: the cache it stands for changed (a job's peaks taken, an item forgotten).
    pub fn clear(&mut self) {
        self.seen.get_mut().unwrap_or_else(PoisonError::into_inner).clear();
    }
}
