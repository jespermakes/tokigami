// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut: the media check stamps a film's files side by side (Jesper Makes fork, 18 Dec 2026).
//!
//! The media check (`media_watch.rs`, thread `media-watch`) takes one stat of every media file
//! when a film opens, one after another. On a cold network drive that is 20 ms a file, and the
//! cabin's 575 files are 11.6 s; with the media index (`hyprcut_media_index.rs` in ui-egui) the
//! opener is done long before, so the load's ready line waited for this. A network drive answers
//! many stats at once, so [`stamps`] asks [`THREADS`] at a time. Every file is still stat'ed, by
//! the same call, and the answers come back in the same order, so what the check sees is what it
//! saw one at a time: a changed file is still a changed file.
//!
//! One hook: `Session::start_media_scan`. `HYPRCUT_MEDIA_INDEX=off` or `HYPRCUT_SKIN=off` gives
//! the stock one-at-a-time check.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::Services;
use crate::media_watch::Stamp;

/// Stats asked at once.
const THREADS: usize = 8;

fn side_by_side() -> bool {
    crate::hyprcut_export::on() && !std::env::var("HYPRCUT_MEDIA_INDEX").is_ok_and(|v| v == "off")
}

/// The stamp of each of `files` (path as the project names it, the file the pool opens there),
/// in their order: what `media_watch` gets from one `file_stamp` a file.
pub(crate) fn stamps(files: BTreeMap<String, String>, services: &dyn Services) -> Vec<(String, Option<Stamp>)> {
    let stamp = |file: &str| services.file_stamp(file).ok().flatten();
    if !side_by_side() || files.len() < 2 {
        return files
            .into_iter()
            .map(|(p, file)| {
                let s = stamp(&file);
                (p, s)
            })
            .collect();
    }
    let files: Vec<(String, String)> = files.into_iter().collect();
    let got: Vec<Mutex<Option<Option<Stamp>>>> = files.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..THREADS.min(files.len()) {
            let _ = std::thread::Builder::new().name("media-watch-stat".into()).spawn_scoped(scope, || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let (Some((_, file)), Some(slot)) = (files.get(i), got.get(i)) else { break };
                    let s = stamp(file);
                    *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(s);
                }
            });
        }
    });
    files
        .into_iter()
        .zip(got)
        .map(|((p, file), slot)| {
            // a file no thread got to (none could start) is stat'ed here
            let s = slot.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner).unwrap_or_else(|| stamp(&file));
            (p, s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_by_side_stamps_are_the_one_at_a_time_stamps_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let mut files = BTreeMap::new();
        for i in 0..40 {
            let path = tmp.path().join(format!("clip-{i:02}.mov"));
            if i % 7 != 3 {
                std::fs::write(&path, vec![0u8; i * 13]).unwrap(); // every seventh is missing
            }
            let p = path.to_str().unwrap().to_string();
            files.insert(p.clone(), p);
        }
        let services = crate::FsServices;
        let one_by_one: Vec<(String, Option<Stamp>)> = files.iter().map(|(p, f)| (p.clone(), services.file_stamp(f).ok().flatten())).collect();
        let together = stamps(files, &services);
        assert_eq!(together, one_by_one);
        assert!(together.iter().any(|s| s.1.is_none()), "a missing file stays without a stamp");
    }
}
