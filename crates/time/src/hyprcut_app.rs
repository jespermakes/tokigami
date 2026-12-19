// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork (Jesper Makes): the name this build writes into the files it makes (the encoder
//! tag of an export, the generator of a project file, the creator of an XMP sidecar).
//!
//! It lives in this crate only because every crate that writes such a name already depends on it,
//! so no dependency is added. Off by default: until [`claim`] is called the name is FilmCraft's
//! own, so the upstream tests and `HYPRCUT_SKIN=off` stay stock.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static OURS: AtomicBool = AtomicBool::new(false);
static FORK: OnceLock<bool> = OnceLock::new();

/// The name of the project this is a fork of.
pub const UPSTREAM: &str = "FilmCraft";
/// Our name.
pub const HYPRCUT: &str = "Tokigami";

/// Our own version, the one the releases and CHANGELOG.md carry (`packaging/tokigami/build-release.sh`
/// refuses a build whose `--version` does not say the CHANGELOG's newest).
pub const VERSION: &str = "0.1.0";

/// The one switch for the fork's behaviour (FAT-04): on unless `HYPRCUT_SKIN=off`, read from the
/// environment once per process. The engine's own behaviour (save lock, `.tokigami` layout, media
/// stamps, captions in exports), the app's skin ([`claim`] and the UI's `hyprcut::enable`) and the
/// CLI's name all follow it, so `HYPRCUT_SKIN=off` means stock everywhere. What a binary opts into
/// on top (the skin, our name in files) is still its own call: an engine test that never claims
/// writes FilmCraft's name with the fork's behaviour on.
pub fn fork_on() -> bool {
    *FORK.get_or_init(|| !skin_off(std::env::var("HYPRCUT_SKIN").ok().as_deref()))
}

/// Whether a `HYPRCUT_SKIN` value turns the fork off.
fn skin_off(value: Option<&str>) -> bool {
    value == Some("off")
}

/// Write Hyprcut's name from now on. The desktop app calls it when the skin goes on.
pub fn claim() {
    OURS.store(true, Ordering::Relaxed);
}

/// [`claim`] unless `HYPRCUT_SKIN=off`, for a binary without the skin (the command line tool).
pub fn claim_from_env() {
    if fork_on() {
        claim();
    }
}

/// True once [`claim`] was called.
pub fn ours() -> bool {
    OURS.load(Ordering::Relaxed)
}

/// The application name to write into a file.
pub fn name() -> &'static str {
    if ours() { HYPRCUT } else { UPSTREAM }
}

/// `text` with the upstream name replaced by ours, when this build is ours.
pub fn renamed(text: &str) -> std::borrow::Cow<'_, str> {
    if ours() && text.contains(UPSTREAM) { text.replace(UPSTREAM, HYPRCUT).into() } else { text.into() }
}

/// What `--version` prints for `program` ("filmcraft" or "filmcraft-cli"): ours, or stock's
/// program name and version (`upstream`) until [`claim`].
pub fn version_line(program: &str, upstream: &str) -> String {
    if ours() { format!("{} {VERSION}", program.replace("filmcraft", "tokigami")) } else { format!("{program} {upstream}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_until_claimed() {
        // Nothing in this test binary calls `claim`, so the stock name must hold.
        assert_eq!(name(), UPSTREAM);
        assert_eq!(renamed("FilmCraft 1.0"), "FilmCraft 1.0");
        assert_eq!(version_line("filmcraft-cli", "0.21.1"), "filmcraft-cli 0.21.1");
    }

    #[test]
    fn only_off_turns_the_fork_off() {
        assert!(skin_off(Some("off")));
        assert!(!skin_off(None) && !skin_off(Some("")) && !skin_off(Some("on")));
    }
}
