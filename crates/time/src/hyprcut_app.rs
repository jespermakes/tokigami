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

/// `text` with the upstream name replaced by ours, when this build is ours: "FilmCraft" becomes
/// "Tokigami", and the commands a user types, `filmcraft` and `filmcraft-cli`, become `tokigami` and
/// `tokigami-cli` (the installer's names, `packaging/tokigami/install.sh`). A path, an identifier or a
/// URI that only contains the word (`share/filmcraft`, `filmcraft_x`, `filmcraft://`) is left alone,
/// and so is either word in a piece of text without spaces that holds a `/` or `\\`
/// (`/films/FilmCraft Previews/a.png`): messages print paths. A file name with spaces in which the
/// word stands alone (`my filmcraft cut.mp4`) can't be told from a sentence and is renamed.
pub fn renamed(text: &str) -> std::borrow::Cow<'_, str> {
    if !ours() || !(text.contains(UPSTREAM) || text.contains("filmcraft")) {
        return text.into();
    }
    commands_renamed(&upstream_renamed(text)).into()
}

/// Phrases that keep FilmCraft's name: its people and the fork's credit to it, and Save a
/// FilmCraft Copy, which writes a file for FilmCraft and so names it.
pub const KEPT: [&str; 4] = ["FilmCraft contributors", "FilmCraft authors", "FilmCraft (storytold/filmcraft)", "FilmCraft Copy"];

/// "FilmCraft" as "Tokigami", except inside a [`KEPT`] phrase.
fn upstream_renamed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(UPSTREAM) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let (put, len) = match KEPT.iter().find(|k| tail.starts_with(**k)) {
            Some(kept) => (*kept, kept.len()),
            None if in_path(&out, &tail[UPSTREAM.len()..]) => (UPSTREAM, UPSTREAM.len()),
            None => (HYPRCUT, UPSTREAM.len()),
        };
        out.push_str(put);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// Every whole-word `filmcraft` or `filmcraft-cli` command in `text`, as ours.
fn commands_renamed(text: &str) -> String {
    const WORD: &str = "filmcraft";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(WORD) {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let after = &tail[WORD.len()..];
        let prev = out.chars().next_back();
        let joined_before = prev.is_some_and(|c| c.is_alphanumeric() || "_./-~\\".contains(c));
        let (word_len, next) = if let Some(cli) = after.strip_prefix("-cli") { (WORD.len() + 4, cli) } else { (WORD.len(), after) };
        let mut next_chars = next.chars();
        let joined_after = match next_chars.next() {
            Some(c) if c.is_alphanumeric() || "_/-.\\".contains(c) => !(c == '.' && next_chars.next().is_none_or(char::is_whitespace)),
            Some(':') => next.starts_with("://") || next.starts_with(":\\"),
            _ => false,
        };
        if joined_before || joined_after || in_path(&out, next) {
            out.push_str(&tail[..word_len]);
        } else {
            out.push_str(if word_len > WORD.len() { "tokigami-cli" } else { "tokigami" });
        }
        rest = &tail[word_len..];
    }
    out.push_str(rest);
    out
}

/// Whether the word between `before` and `after` sits in a path: the run of non-space text around
/// it holds a `/` or `\\`.
fn in_path(before: &str, after: &str) -> bool {
    let left = before.rsplit(char::is_whitespace).next().unwrap_or("");
    let right = after.split(char::is_whitespace).next().unwrap_or("");
    left.contains(['/', '\\']) || right.contains(['/', '\\'])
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

    /// FilmCraft's people, the credit and Save a FilmCraft Copy keep the name; the app's name changes.
    #[test]
    fn kept_phrases_keep_the_name() {
        assert_eq!(upstream_renamed("FilmCraft could not save. Use Save a FilmCraft Copy…"), "Tokigami could not save. Use Save a FilmCraft Copy…");
        assert_eq!(upstream_renamed("by the FilmCraft authors"), "by the FilmCraft authors");
    }

    /// The commands a user types are renamed; paths, identifiers and URIs that hold the word are not.
    #[test]
    fn only_whole_commands_are_renamed() {
        assert_eq!(commands_renamed("filmcraft-cli: bad\nRun `filmcraft-cli help`."), "tokigami-cli: bad\nRun `tokigami-cli help`.");
        assert_eq!(commands_renamed("Usage: filmcraft [options]"), "Usage: tokigami [options]");
        assert_eq!(commands_renamed("(filmcraft --control PORT)."), "(tokigami --control PORT).");
        for kept in ["~/.local/share/filmcraft/x", "filmcraft_time", "filmcraft://document", "crates/filmcraft-cli", "FILMCRAFT_X", "ai.storyteller.filmcraft"]
        {
            assert_eq!(commands_renamed(kept), kept);
        }
    }

    /// Messages print paths (an export's file, a locked film): a folder named after FilmCraft stays
    /// as it is on the drive, or the message points at a path that does not exist.
    #[test]
    fn paths_in_messages_keep_the_word() {
        for kept in ["rendered 2 → /films/FilmCraft Previews/a.png", "can't lock C:\\Films\\FilmCraft\\cut.fcproj", "exported /tmp/filmcraft out/x.mp4"] {
            assert_eq!(commands_renamed(&upstream_renamed(kept)), kept);
        }
        assert_eq!(commands_renamed(&upstream_renamed("FilmCraft could not open /films/a.mp4")), "Tokigami could not open /films/a.mp4");
        assert_eq!(commands_renamed("filmcraft-cli: can't read /films/a.mp4"), "tokigami-cli: can't read /films/a.mp4");
    }

    #[test]
    fn only_off_turns_the_fork_off() {
        assert!(skin_off(Some("off")));
        assert!(!skin_off(None) && !skin_off(Some("")) && !skin_off(Some("on")));
    }
}
