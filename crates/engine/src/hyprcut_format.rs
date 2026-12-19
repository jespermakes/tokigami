//! Hyprcut fork: Tokigami's own film file, `.tokigami`.
//!
//! A `.tokigami` holds the same film as a `.fcproj`, written for reading ([`film_bytes`]):
//! lean under our own header (AF-9, `filmcraft_format::hyprcut_lean`: defaults left out, times in
//! seconds), on by default since 18 Dec 2026 ([`lean`]). With `HYPRCUT_LEAN_FILM=off`, or when the
//! lean film does not prove itself, it is FilmCraft's own JSON laid out one value per line (AF-1),
//! which every FilmCraft build reads. A `.fcproj` stays the
//! encoder's compact line, byte for byte what stock writes. Every place that asks "is this a film?"
//! asks [`is_film`], so both extensions open, import, recover and save the same way. Which one a
//! new film gets is the interface's choice (`ui-egui/src/hyprcut_format.rs`); the engine never
//! renames a file.

use std::path::Path;

/// Tokigami's own film extension, without the dot.
pub const EXT: &str = "tokigami";
/// FilmCraft's film extension, without the dot. Every `.fcproj` keeps opening and saving as itself.
pub const STOCK_EXT: &str = "fcproj";
/// Both film extensions, ours first.
pub const EXTS: [&str; 2] = [EXT, STOCK_EXT];

/// Whether `ext` (no dot, any case) names a film file.
pub fn is_film_ext(ext: &str) -> bool {
    EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e))
}

/// Whether `path` ends in a film extension, `.tokigami` or `.fcproj`, in any case.
pub fn is_film(path: impl AsRef<Path>) -> bool {
    path.as_ref().extension().and_then(|e| e.to_str()).is_some_and(is_film_ext)
}

/// Whether a film written to `path` is laid out for reading: a `.tokigami`, with the fork on
/// (`HYPRCUT_SKIN=off` writes every film as stock does).
pub fn readable(path: &str) -> bool {
    readable_when(crate::hyprcut_export::on(), path)
}

fn readable_when(on: bool, path: &str) -> bool {
    on && std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Whether a `.tokigami` is written lean: yes unless `HYPRCUT_LEAN_FILM` is `off` (or `0`, `no`,
/// `false`). On by default since the ship after the one that brought the reader (18 Dec
/// 2026): the build a one-build rollback goes back to (`95180952c`) reads lean films, so nothing
/// saved lean is lost to it. `off` writes FilmCraft's envelope laid out, which every build reads.
pub fn lean() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_LEAN.with(std::cell::Cell::get) {
        return on;
    }
    lean_when(std::env::var("HYPRCUT_LEAN_FILM").ok().as_deref())
}

#[cfg(test)]
thread_local! {
    /// Tests choose lean or not on their own thread; `None` follows the environment.
    static TEST_LEAN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Write `.tokigami` films lean (`Some(true)`), not (`Some(false)`) or as the environment says
/// (`None`), on this thread (tests only).
#[cfg(test)]
pub fn set_test_lean(on: Option<bool>) {
    TEST_LEAN.with(|t| t.set(on));
}

fn lean_when(var: Option<&str>) -> bool {
    !var.is_some_and(|v| ["off", "0", "no", "false"].iter().any(|o| v.trim().eq_ignore_ascii_case(o)))
}

/// What the film file at `path` holds, from the encoder's compact bytes: a lean film when
/// [`readable`] and [`lean`], FilmCraft's laid out when only [`readable`], otherwise those bytes
/// untouched.
pub fn film_bytes(path: &str, compact: Vec<u8>) -> Vec<u8> {
    film_bytes_of(path, &compact).unwrap_or(compact)
}

/// [`film_bytes`] when it is not `compact` itself.
pub fn film_bytes_of(path: &str, compact: &[u8]) -> Option<Vec<u8>> {
    film_bytes_when(lean(), path, compact)
}

/// [`film_bytes_of`] with [`lean`] already asked: a save worker asks on the thread that saves.
pub fn film_bytes_when(lean: bool, path: &str, compact: &[u8]) -> Option<Vec<u8>> {
    readable(path).then(|| written(lean, compact))
}

/// A `.tokigami`'s bytes: lean when `lean` and the lean film proves itself, else laid out.
pub fn written(lean: bool, compact: &[u8]) -> Vec<u8> {
    if lean {
        match filmcraft_format::hyprcut_lean::write(compact) {
            Ok(b) => return b,
            Err(e) => log::warn!("lean film not written, FilmCraft's layout instead: {e}"),
        }
    }
    filmcraft_format::hyprcut_readable::layout(compact)
}

/// `path` without its film extension, and that extension as written (`fcproj` when it has none).
pub fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once('.') {
        Some((stem, ext)) if is_film_ext(ext) && !ext.contains(['/', '\\']) => (stem, ext),
        _ => (path, STOCK_EXT),
    }
}

#[cfg(test)]
#[path = "hyprcut_format_tests.rs"]
mod session_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_extensions_are_films_in_any_case() {
        for p in ["/a/cut.tokigami", "/a/CUT.TOKIGAMI", "cut.fcproj", "Cut.FcProj"] {
            assert!(is_film(p), "{p}");
        }
        for p in ["cut.mp4", "tokigami", ".tokigami", "a.tokigami.mov", "a.fcprojx", "a.fcmod", ""] {
            assert!(!is_film(p), "{p}");
        }
    }

    #[test]
    fn only_a_tokigami_with_the_fork_on_is_laid_out() {
        assert!(readable_when(true, "/a/cut.tokigami") && readable_when(true, "/a/CUT.Tokigami"));
        for (on, p) in [(false, "/a/cut.tokigami"), (true, "/a/cut.fcproj"), (true, "/a/cut.FCPROJ"), (true, "/a.tokigami/cut")] {
            assert!(!readable_when(on, p), "{on} {p}");
        }
    }

    #[test]
    fn the_lean_switch_is_on_unless_turned_off() {
        for on in [None, Some(""), Some("on"), Some("ON"), Some("1"), Some("yes"), Some("true"), Some("lean")] {
            assert!(lean_when(on), "{on:?}");
        }
        for off in ["off", "OFF", "0", "no", "false", " off "] {
            assert!(!lean_when(Some(off)), "{off}");
        }
    }

    #[test]
    fn split_keeps_the_extension_the_file_has() {
        assert_eq!(split("/a/cut.tokigami"), ("/a/cut", "tokigami"));
        assert_eq!(split("/a/cut.FCPROJ"), ("/a/cut", "FCPROJ"));
        assert_eq!(split("/a.b/cut"), ("/a.b/cut", "fcproj"));
    }
}
