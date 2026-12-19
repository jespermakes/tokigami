// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut (Jesper Makes fork): the proxies that would not open (SP-03, 19 Dec 2026).
//!
//! Upstream's pool caches a proxy that opened, never one that failed, so every look at an item
//! whose proxy is missing tried the drive again: the timeline's waveforms looked every frame,
//! 136 290 UI-thread drive calls in 20 s on the door film with its 48 proxies gone. A failure is
//! now kept for the proxy path it failed on until the item's sources are let go (a file read anew,
//! a relink, a new project) or a proxy is attached to it.
//!
//! [`ProxyFailures::epoch`] moves whenever a proxy opens, fails or is forgotten, so a view that
//! caches what the pool answered (the waveforms) knows when to ask again.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use filmcraft_project::ItemId;

/// The proxy keys (`proxy:<path>`) that failed to open, by item.
#[derive(Default)]
pub struct ProxyFailures {
    failed: RwLock<HashMap<ItemId, String>>,
    epoch: AtomicU64,
}

impl ProxyFailures {
    /// Whether the proxy `key` of `item` already failed to open.
    pub fn failed(&self, item: ItemId, key: &str) -> bool {
        self.failed.read().unwrap_or_else(PoisonError::into_inner).get(&item).is_some_and(|k| k == key)
    }

    /// The proxy `key` of `item` failed to open.
    pub fn note(&self, item: ItemId, key: String) {
        self.failed.write().unwrap_or_else(PoisonError::into_inner).insert(item, key);
        self.bump();
    }

    /// `item`'s proxy may open now: try it again.
    pub fn forget(&self, item: ItemId) {
        if self.failed.write().unwrap_or_else(PoisonError::into_inner).remove(&item).is_some() {
            self.bump();
        }
    }

    /// Try every proxy again (a new project).
    pub fn clear(&self) {
        self.failed.write().unwrap_or_else(PoisonError::into_inner).clear();
        self.bump();
    }

    /// The pool's proxies changed (one opened).
    pub fn bump(&self) {
        self.epoch.fetch_add(1, Ordering::Relaxed);
    }

    /// Moves on every change of what the pool answers about proxies.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use filmcraft_project::MediaRef;

    use crate::media_test_util::{make_movie, session_with};

    #[test]
    fn hyprcut_a_missing_proxy_is_tried_once_until_attached_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let film = dir.path().join("clip.mov");
        make_movie(&film, filmcraft_media::DemoScene::Aurora, 64, 36, 6);
        let (mut s, items, _) = session_with(&[film.as_path()]);
        let item = items[0];
        let proxy = dir.path().join("proxy.mov");
        Arc::make_mut(&mut s.project).item_mut(item).and_then(|it| it.as_media_mut()).expect("media").proxy =
            Some(MediaRef::File { path: proxy.to_string_lossy().into_owned() });
        s.media.set_use_proxies(true);
        // the original's source, plus the proxy's once one opened
        let proxied = |s: &crate::Session| s.media.open_sources() > 1;

        let before = s.media.hyprcut_stamp();
        assert!(s.source(item).is_some(), "the original stands in");
        assert!(!proxied(&s));
        assert_ne!(s.media.hyprcut_stamp(), before, "a failure moves the stamp");

        // the proxy turns up; the pool does not look again on its own
        std::fs::copy(&film, &proxy).expect("copy");
        let stamp = s.media.hyprcut_stamp();
        assert!(s.source(item).is_some());
        assert!(!proxied(&s), "a proxy that failed is not opened again on every look");
        assert_eq!(s.media.hyprcut_stamp(), stamp, "nothing changed, so the stamp holds");

        s.media.hyprcut_proxy_attached(item);
        assert!(s.source(item).is_some());
        assert!(proxied(&s), "attached again, it is tried and opens");
    }
}
