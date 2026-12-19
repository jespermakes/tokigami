// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami's own data folder (Jesper Makes fork): `$XDG_DATA_HOME/tokigami`, else
//! `~/.local/share/tokigami`, so it never shares preferences, autosave or the agent link with an
//! installed FilmCraft (`~/.local/share/filmcraft`).
//!
//! Here, not in the window's crate, so the command line tool takes the same folder: plain
//! `tokigami-cli mcp` finds the open window through the agent link file in this folder, and found
//! nothing while the tool still looked in FilmCraft's.
//!
//! **The move from `hyprcut`.** Builds before 18 Dec 2026 used `hyprcut` for the data folder and
//! the cache folder. [`move_old_folders`] moves them once, at start, before anything reads them:
//!
//! - only the old folder: one `rename` (same parent, so the same filesystem: atomic), then a
//!   relative link `hyprcut -> tokigami` in its place, because an installed add-on's venv holds
//!   absolute paths into the old folder (uv's editable finders). The cache gets no link.
//! - the rename fails and the new folder is still missing: the data folder is copied to
//!   `tokigami.part-<pid>`, checked file by file against the old one, then renamed to `tokigami`.
//!   The old folder stays as it was, and the log says so. Nothing is ever deleted but our own
//!   half-made copy. The cache is not copied: it rebuilds.
//! - both folders: the new one is used and the old one left alone, with one log line.
//! - neither, or the old name is already our link: nothing to do.
//!
//! **Two starts at once.** No lock is needed: every step is a single `rename`, which the kernel
//! does atomically. If two processes both see only the old folder, one rename wins; the other gets
//! an error (the old folder is gone, or the new name is taken) and then finds `tokigami` in place,
//! so it uses it and copies nothing. A copy goes to a name only its own process uses, and becomes
//! `tokigami` only by a rename that fails if another process got there first.

use std::path::{Path, PathBuf};

/// The folder's name.
pub const DATA_FOLDER: &str = "tokigami";
/// The name builds before 18 Dec 2026 used for the data and cache folders.
pub const OLD_FOLDER: &str = "hyprcut";

/// The folder from `XDG_DATA_HOME` and `HOME` (relative values are ignored, as XDG says).
pub fn data_dir_from(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    data_base(xdg_data_home, home).map(|d| d.join(DATA_FOLDER))
}

/// The folder data folders live in: `XDG_DATA_HOME`, else `~/.local/share`.
fn data_base(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let xdg = xdg_data_home.filter(|p| p.is_absolute());
    xdg.or_else(|| home.filter(|h| h.is_absolute()).map(|h| h.join(".local/share")))
}

/// The folder cache folders live in: `XDG_CACHE_HOME`, else `~/.cache`.
fn cache_base(xdg_cache_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let xdg = xdg_cache_home.filter(|p| p.is_absolute());
    xdg.or_else(|| home.filter(|h| h.is_absolute()).map(|h| h.join(".cache")))
}

/// Tokigami's data folder from the environment: `$XDG_DATA_HOME/tokigami`, else
/// `~/.local/share/tokigami` (FAT-04: the one place the fork works it out). A session's own data
/// folder (`--data-dir`, `FILMCRAFT_DATA_DIR`) is the session's `persistence.data_dir`, not this.
pub fn data() -> Option<PathBuf> {
    data_dir_from(env("XDG_DATA_HOME"), env("HOME"))
}

/// Tokigami's cache folder: `$XDG_CACHE_HOME/tokigami`, else `~/.cache/tokigami`.
pub fn cache() -> Option<PathBuf> {
    cache_base(env("XDG_CACHE_HOME"), env("HOME")).map(|d| d.join(DATA_FOLDER))
}

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Select our data folder for this process, unless `ours` is false (the skin is off),
/// `FILMCRAFT_DATA_DIR` is set, or a launch profile already chose a root. Call it once at start,
/// before any data is read; a `--data-dir` given on the command line still wins where it is read.
pub fn claim(ours: bool) {
    claim_given(ours, None);
}

/// [`claim`], when the command line may have `given` a data folder: the old folders are moved
/// even then (the add-ons folder is always ours), but the given folder is kept. Then the settings
/// files of older builds are copied to their new names in the folder this session uses
/// (`hyprcut_settings::move_old`), from the old `hyprcut` folder too when it still stands beside
/// ours.
pub fn claim_given(ours: bool, given: Option<&Path>) {
    if !ours {
        return;
    }
    move_old_folders();
    if given.is_none()
        && env("FILMCRAFT_DATA_DIR").is_none()
        && crate::autosave::data_dir_override().is_none()
        && let Some(dir) = data()
    {
        let _ = std::fs::create_dir_all(&dir);
        let _ = crate::autosave::set_data_dir_override(dir);
    }
    if let Some(dir) = given.map(Path::to_path_buf).or_else(crate::autosave::default_data_dir) {
        let old = old_beside(&dir);
        crate::hyprcut_settings::move_old_logged(&dir, old.as_deref());
    }
}

/// The old `hyprcut` data folder, when `dir` is our own data folder and the old one still stands
/// as a folder of its own (both folders were there at the move, or its rename failed); a link to
/// ours is not one.
fn old_beside(dir: &Path) -> Option<PathBuf> {
    if data().as_deref() != Some(dir) {
        return None;
    }
    let old = data_base(env("XDG_DATA_HOME"), env("HOME"))?.join(OLD_FOLDER);
    std::fs::symlink_metadata(&old).is_ok_and(|m| m.is_dir()).then_some(old)
}

/// Moves the data and cache folders of older builds to their new names (the module's rules).
/// Asks the drive: call it at start, before the window opens.
pub fn move_old_folders() {
    if let Some(base) = data_base(env("XDG_DATA_HOME"), env("HOME")) {
        report("data", &base, move_old(&base, Keep::Data));
    }
    if let Some(base) = cache_base(env("XDG_CACHE_HOME"), env("HOME")) {
        report("cache", &base, move_old(&base, Keep::Cache));
    }
}

fn report(what: &str, base: &Path, moved: Moved) {
    let (old, new) = (base.join(OLD_FOLDER).display().to_string(), base.join(DATA_FOLDER).display().to_string());
    match moved {
        Moved::Nothing => {}
        Moved::Renamed => log::info!("moved the {what} folder {old} to {new}"),
        Moved::Copied(why) => log::warn!("copied the {what} folder {old} to {new} (rename failed: {why}); {old} is left as it was"),
        Moved::Kept => log::info!("both {old} and {new} exist: using {new}, {old} left alone"),
        Moved::Failed(why) => log::warn!("could not move the {what} folder {old} to {new}: {why}; {new} starts fresh, {old} is left as it was"),
    }
}

/// Which folder is moved: the data folder gets a link and a copy when the rename fails; the cache
/// neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Data,
    Cache,
}

/// What [`move_old`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// No old folder (or only our link from an earlier move).
    Nothing,
    /// Renamed in one step.
    Renamed,
    /// The rename failed (why); copied and checked, the old folder left in place.
    Copied(String),
    /// Both existed: the new one is used, the old one untouched.
    Kept,
    /// Neither a rename nor a copy worked; the old folder is untouched.
    Failed(String),
}

/// Moves `base/hyprcut` to `base/tokigami` once, by the module's rules.
pub fn move_old(base: &Path, keep: Keep) -> Moved {
    move_old_with(base, keep, &|from, to| std::fs::rename(from, to))
}

fn move_old_with(base: &Path, keep: Keep, rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>) -> Moved {
    let (old, new) = (base.join(OLD_FOLDER), base.join(DATA_FOLDER));
    if !real_dir(&old) {
        return Moved::Nothing;
    }
    if exists(&new) {
        return Moved::Kept;
    }
    let why = match rename(&old, &new) {
        Ok(()) => {
            if keep == Keep::Data {
                link(&old);
            }
            return Moved::Renamed;
        }
        Err(e) => e.to_string(),
    };
    // another start may have moved it meanwhile
    if exists(&new) {
        return if real_dir(&old) { Moved::Kept } else { Moved::Nothing };
    }
    if keep == Keep::Cache {
        return Moved::Failed(why);
    }
    let part = base.join(format!("{DATA_FOLDER}.part-{}", std::process::id()));
    let copied =
        copy_tree(&old, &part).and_then(|()| if same_tree(&old, &part) { Ok(()) } else { Err(std::io::Error::other("the copy differs from the old folder")) });
    let placed = copied.and_then(|()| std::fs::rename(&part, &new));
    match placed {
        Ok(()) => Moved::Copied(why),
        Err(e) => {
            // only our own half-made copy goes; the old folder stays
            let _ = std::fs::remove_dir_all(&part);
            if exists(&new) { Moved::Kept } else { Moved::Failed(format!("{why}; copy: {e}")) }
        }
    }
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// A folder, not a link to one.
fn real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// The old name, pointing at the new folder.
fn link(old: &Path) {
    #[cfg(unix)]
    if let Err(e) = std::os::unix::fs::symlink(DATA_FOLDER, old) {
        log::warn!("could not leave a link at {}: {e}", old.display());
    }
    #[cfg(not(unix))]
    let _ = old;
}

/// Copies folders, files and links (as links) from `from` into the new folder `to`.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&src, &dst)?;
        } else if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_link(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)
}

#[cfg(not(unix))]
fn copy_link(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::copy(src, dst).map(|_| ())
}

/// Every entry under `root`: its path inside, and its kind with the size of a file or the target of
/// a link. Sorted.
fn listing(root: &Path) -> Option<Vec<(PathBuf, String)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) -> Option<()> {
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let path = entry.path();
            let rel = path.strip_prefix(root).ok()?.to_path_buf();
            let kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                out.push((rel, format!("link {}", std::fs::read_link(&path).ok()?.display())));
            } else if kind.is_dir() {
                out.push((rel, "dir".into()));
                walk(root, &path, out)?;
            } else {
                out.push((rel, format!("file {}", entry.metadata().ok()?.len())));
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort();
    Some(out)
}

/// The two folders hold the same entries, files of the same size and links to the same places.
fn same_tree(a: &Path, b: &Path) -> bool {
    listing(a).is_some_and(|l| Some(l) == listing(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn old_folder(base: &Path) -> PathBuf {
        let old = base.join(OLD_FOLDER);
        fs::create_dir_all(old.join("autosave")).unwrap();
        fs::write(old.join("autosave/door.fcproj.autosave"), "film").unwrap();
        fs::write(old.join("preferences.json"), "{}").unwrap();
        fs::create_dir_all(old.join("addons/vocut/releases/v1")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("releases/v1", old.join("addons/vocut/current")).unwrap();
        old
    }

    #[test]
    fn only_the_old_folder_is_moved_and_its_name_points_at_the_new_one() {
        let tmp = tempfile::tempdir().unwrap();
        let before = listing(&old_folder(tmp.path())).unwrap();
        assert_eq!(move_old(tmp.path(), Keep::Data), Moved::Renamed);
        let new = tmp.path().join(DATA_FOLDER);
        assert_eq!(listing(&new).unwrap(), before, "everything arrived, add-on link included");
        assert!(!real_dir(&tmp.path().join(OLD_FOLDER)), "the old folder is gone");
        #[cfg(unix)]
        assert!(tmp.path().join(OLD_FOLDER).join("autosave/door.fcproj.autosave").is_file(), "old absolute paths still reach the files");
        assert_eq!(move_old(tmp.path(), Keep::Data), Moved::Nothing, "a second start does nothing");
    }

    #[test]
    fn the_cache_is_moved_without_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join(OLD_FOLDER).join("posters")).unwrap();
        assert_eq!(move_old(tmp.path(), Keep::Cache), Moved::Renamed);
        assert!(tmp.path().join(DATA_FOLDER).join("posters").is_dir());
        assert!(!exists(&tmp.path().join(OLD_FOLDER)));
    }

    #[test]
    fn with_both_the_new_one_is_used_and_the_old_one_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let before = listing(&old_folder(tmp.path())).unwrap();
        fs::create_dir_all(tmp.path().join(DATA_FOLDER)).unwrap();
        fs::write(tmp.path().join(DATA_FOLDER).join("preferences.json"), "{\"new\":1}").unwrap();
        assert_eq!(move_old(tmp.path(), Keep::Data), Moved::Kept);
        assert_eq!(listing(&tmp.path().join(OLD_FOLDER)).unwrap(), before);
        assert_eq!(fs::read_to_string(tmp.path().join(DATA_FOLDER).join("preferences.json")).unwrap(), "{\"new\":1}");
    }

    #[test]
    fn with_neither_nothing_happens() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(move_old(tmp.path(), Keep::Data), Moved::Nothing);
        assert!(!exists(&tmp.path().join(DATA_FOLDER)) && !exists(&tmp.path().join(OLD_FOLDER)));
    }

    #[test]
    fn a_failing_rename_copies_checks_and_keeps_the_old_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let before = listing(&old_folder(tmp.path())).unwrap();
        let moved = move_old_with(tmp.path(), Keep::Data, &|_, _| Err(std::io::Error::other("cross-device")));
        assert!(matches!(moved, Moved::Copied(_)), "{moved:?}");
        assert_eq!(listing(&tmp.path().join(OLD_FOLDER)).unwrap(), before, "the old folder is untouched");
        assert_eq!(listing(&tmp.path().join(DATA_FOLDER)).unwrap(), before, "the copy has it all");
        let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 2, "no half-made copy left: {left:?}");
    }

    #[test]
    fn a_failing_cache_rename_starts_fresh_and_copies_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join(OLD_FOLDER).join("posters")).unwrap();
        let moved = move_old_with(tmp.path(), Keep::Cache, &|_, _| Err(std::io::Error::other("busy")));
        assert!(matches!(moved, Moved::Failed(_)), "{moved:?}");
        assert!(real_dir(&tmp.path().join(OLD_FOLDER)) && !exists(&tmp.path().join(DATA_FOLDER)));
    }

    /// The race: another start renames the folder between this one's look and its own rename.
    #[test]
    fn a_rename_lost_to_another_start_copies_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let before = listing(&old_folder(tmp.path())).unwrap();
        let other = |from: &Path, to: &Path| {
            fs::rename(from, to).unwrap();
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        };
        assert_eq!(move_old_with(tmp.path(), Keep::Data, &other), Moved::Nothing);
        assert_eq!(listing(&tmp.path().join(DATA_FOLDER)).unwrap(), before);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1, "no copy beside it");
    }

    /// FAT-04: the data and cache folders are worked out here only. Every other file of ours asks
    /// [`data`] or [`cache`], so a rename is one edit (tests below the `#[cfg(test)]` line may set
    /// the variables).
    #[test]
    fn no_other_file_of_ours_works_out_the_folders() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut found = Vec::new();
        for krate in ["engine", "ui-egui", "automation"] {
            for entry in fs::read_dir(crates.join(krate).join("src")).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("hyprcut") || !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "hyprcut_data.rs" {
                    continue;
                }
                let text = fs::read_to_string(entry.path()).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap_or_default();
                for needle in ["\"XDG_DATA_HOME\"", "\"XDG_CACHE_HOME\"", "\".cache\"", "\".local/share\""] {
                    if code.contains(needle) {
                        found.push(format!("{krate}/{name}: {needle}"));
                    }
                }
            }
        }
        assert!(found.is_empty(), "ask hyprcut_data::data() or cache(): {found:?}");
    }
}
