//! Tokigami's quick import window (Jesper Makes fork, 19 Dec 2026): the choices it shows, as
//! commands, so a key, a click, the palette and an agent all reach them. The window belongs to
//! the open editor, which answers these first (`hyprcut_import` in ui-egui); headless they answer
//! an error that says so, except Sync and Import Whole Folder with a path, which need no window.
//!
//! **Sync** (Jesper, 19 Dec 2026: "users should be able to target a project assets folder and
//! sync them to their project"). A folder comes in as a bin named after it, each sub-folder a bin
//! inside; run it again on the same folder and only what is new comes in, into the bins that are
//! already there. Nothing is imported twice, nothing in the film is removed or moved. Premiere
//! projects in the folders are left out and counted (a project file chosen by itself still
//! imports). The walk asks the drive through the host services, so the import-ahead worker keeps
//! its answers and the window never waits on the drive (`hyprcut_prefetch`).

use std::collections::HashSet;

use filmcraft_project::{BinEntry, BinId};
use serde_json::{Value, json};

use crate::Services;
use crate::commands::{CommandSpec, NamedKeys, always, bad};
use crate::media_browser::{base_name, list};
use crate::{Result, Session};

/// Bring a folder's new media into the film, mirrored as bins; what is in the film already stays.
pub const SYNC: &str = "hyprcut.import.sync";

/// Import everything under the folder being browsed, its sub-folders as bins.
pub const FOLDER: &str = "hyprcut.import.folder";
/// Mark the chosen row (a file or a folder), or unmark it.
pub const MARK: &str = "hyprcut.import.mark";
/// Mark every row the window lists now (after narrowing and the kind).
pub const MARK_ALL: &str = "hyprcut.import.markAll";
/// Unmark everything.
pub const MARK_NONE: &str = "hyprcut.import.markNone";
/// Show only one kind of file: video, audio, stills, or all.
pub const KIND: &str = "hyprcut.import.kind";
/// Import what is marked, or the chosen row.
pub const GO: &str = "hyprcut.import.go";

type Run = fn(&mut Session, &Value) -> Result<Value>;

/// The kinds `hyprcut.import.kind` takes, in the order its key cycles them.
pub const KINDS: [&str; 4] = ["all", "video", "audio", "stills"];

fn spec(id: &'static str, label: &'static str, params: &'static str, run: Run) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: false, named: NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(
            SYNC,
            "Sync Folder into the Film",
            r#"{"paths":[string] | "path":string, "bin":int?}  (folders as bins, sub-folders inside; only files not in the film yet come in; again later brings only the new ones)"#,
            sync,
        ),
        spec(
            FOLDER,
            "Import Whole Folder",
            r#"{"path":string?}  (syncs the folder: everything under it not in the film yet, sub-folders as bins; without path, the folder the quick import browses)"#,
            folder,
        ),
        spec(MARK, "Quick Import: Mark", r#"{"path":string?}  (the chosen row when left out; a folder can be marked)"#, window_only),
        spec(MARK_ALL, "Quick Import: Mark All Listed", "{}  (every row listed now, after narrowing and the kind)", window_only),
        spec(MARK_NONE, "Quick Import: Mark None", "{}", window_only),
        spec(KIND, "Quick Import: Show Kind", r#"{"kind":"all"|"video"|"audio"|"stills"?}  (the next kind when left out)"#, window_only),
        spec(GO, "Quick Import: Import Marked", r#"{"place":bool?}  (the marked rows, or the chosen one; place puts files at the playhead)"#, window_only),
    ]
}

fn window_only(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad("hyprcut.import", "the quick import belongs to the open window; there is none here. Import by path with mediaBrowser.import {\"paths\": [...]}"))
}

/// Headless Import Whole Folder: the folder by path, as Media Browser's Import takes it.
fn folder(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(path) = p.get("path").and_then(Value::as_str) else {
        return Err(bad(FOLDER, "no quick import is open here; give the folder as {\"path\": ...}"));
    };
    s.execute(SYNC, json!({"paths": [path]}))
}

/// Most folders one sync walks, and how deep: symlinked folders can loop.
const MAX_FOLDERS: usize = 4096;
const MAX_DEPTH: usize = 32;

/// A folder's media, as a tree.
#[derive(Debug, Default)]
struct Tree {
    name: String,
    files: Vec<String>,
    subs: Vec<Tree>,
}

/// What a walk found besides the tree: folders it could not read, files it left out.
#[derive(Default)]
struct Walked {
    errors: Vec<String>,
    projects: usize,
    budget: usize,
}

/// The media under `dir`; sub-folders with none are dropped.
fn walk(services: &dyn Services, dir: &str, depth: usize, w: &mut Walked) -> Option<Tree> {
    w.budget = w.budget.checked_sub(1)?;
    let entries = match list(services, dir, "all") {
        Ok(e) => e,
        Err(e) => {
            w.errors.push(format!("{dir}: {e}"));
            return None;
        }
    };
    let mut tree = Tree { name: base_name(dir), ..Tree::default() };
    for e in entries {
        match e.kind {
            "folder" if depth < MAX_DEPTH => tree.subs.extend(walk(services, &e.path, depth + 1, w)),
            "video" | "audio" | "image" => tree.files.push(e.path),
            "project" => w.projects += 1,
            _ => {}
        }
    }
    (!tree.files.is_empty() || !tree.subs.is_empty()).then_some(tree)
}

/// Whether anything under `tree` is not in the film yet.
fn has_new(tree: &Tree, known: &HashSet<String>) -> bool {
    tree.files.iter().any(|f| !known.contains(f)) || tree.subs.iter().any(|t| has_new(t, known))
}

/// The bin named `name` directly inside `parent` (the film's top when `None`).
fn child_bin(s: &Session, parent: Option<BinId>, name: &str) -> Option<BinId> {
    let bin = match parent {
        Some(p) => s.project.root.find_bin(p)?,
        None => &s.project.root,
    };
    bin.children.iter().find_map(|c| match c {
        BinEntry::Bin(b) if b.name == name => Some(b.id),
        _ => None,
    })
}

/// What one sync did, as its answer.
#[derive(Default)]
struct Synced {
    items: Vec<Value>,
    bins: Vec<u64>,
    known: usize,
    errors: Vec<String>,
}

/// Import `files` that are not in the film into `bin`.
fn bring(s: &mut Session, files: &[String], bin: Option<BinId>, known: &HashSet<String>, out: &mut Synced) {
    let new: Vec<&String> = files.iter().filter(|f| !known.contains(*f)).collect();
    out.known += files.len() - new.len();
    if new.is_empty() {
        return;
    }
    let mut q = json!({"paths": new, "imageSequence": false});
    if let Some(b) = bin {
        q["bin"] = json!(b.0);
    }
    match s.execute("file.import", q) {
        Ok(r) => {
            out.items.extend(r.get("items").and_then(Value::as_array).cloned().unwrap_or_default());
            out.errors.extend(r.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
        }
        Err(e) => out.errors.push(e.to_string()),
    }
}

/// Sync `tree` into the bin of its name inside `parent`, made when it is not there.
fn sync_tree(s: &mut Session, tree: &Tree, parent: Option<BinId>, known: &HashSet<String>, out: &mut Synced) -> Result<()> {
    if !has_new(tree, known) {
        out.known += count(tree);
        return Ok(());
    }
    let bin = match child_bin(s, parent, &tree.name) {
        Some(b) => b,
        None => {
            let name = tree.name.clone();
            let b = s.edit("New Bin", |pr, _| Ok(pr.add_bin(&name, parent)))?;
            out.bins.push(b.0);
            b
        }
    };
    bring(s, &tree.files, Some(bin), known, out);
    // as deep as the walk went, which is bounded
    for sub in &tree.subs {
        sync_tree(s, sub, Some(bin), known, out)?;
    }
    Ok(())
}

fn count(tree: &Tree) -> usize {
    tree.files.len() + tree.subs.iter().map(count).sum::<usize>()
}

/// The files the film's media items point at, as the walk spells them.
fn in_film(s: &Session) -> HashSet<String> {
    s.project
        .items
        .values()
        .filter_map(|i| match i.as_media().map(|m| &m.media) {
            Some(filmcraft_project::MediaRef::File { path }) => Some(s.media.follow(path).unwrap_or_else(|_| path.clone())),
            _ => None,
        })
        .collect()
}

/// `hyprcut.import.sync {paths | path, bin?}`.
fn sync(s: &mut Session, p: &Value) -> Result<Value> {
    let mut paths: Vec<String> =
        p.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    paths.extend(p.get("path").and_then(Value::as_str).map(str::to_string));
    if paths.is_empty() {
        return Err(bad(SYNC, "give the folder as {\"path\": ...} or {\"paths\": [...]}"));
    }
    let parent = p.get("bin").and_then(Value::as_u64).map(BinId);
    let mut w = Walked { budget: MAX_FOLDERS, ..Walked::default() };
    let mut trees = Vec::new();
    let mut files = Vec::new();
    for path in &paths {
        let folder = matches!(s.services.list_entries(path), Some(Ok(_))) && crate::media_browser::kind_of(path).is_none();
        if !folder {
            files.push(path.clone());
            continue;
        }
        match walk(&*s.services, path, 0, &mut w) {
            Some(t) => trees.push(t),
            None => w.errors.push(format!("{path}: no media files")),
        }
    }
    if w.projects > 0 {
        let n = w.projects;
        w.errors.push(if n == 1 {
            "1 Premiere project in the folders left out (choose a project file to import it)".into()
        } else {
            format!("{n} Premiere projects in the folders left out (choose a project file to import it)")
        });
    }
    if trees.is_empty() && files.is_empty() {
        return Err(bad(SYNC, w.errors.join("; ")));
    }
    let known = in_film(s);
    let label = match &paths[..] {
        [one] => format!("Sync {}", base_name(one)),
        _ => "Sync".into(),
    };
    let mut out = Synced { errors: w.errors, ..Synced::default() };
    s.one_undo_step_or_none(&label, |s| {
        bring(s, &files, parent, &known, &mut out);
        for t in &trees {
            sync_tree(s, t, parent, &known, &mut out)?;
        }
        Ok(())
    })?;
    Ok(json!({"items": out.items, "bins": out.bins, "known": out.known, "errors": out.errors}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tenth of a second of silent 8 kHz mono PCM, so `file.import` takes it.
    fn wav() -> Vec<u8> {
        let data = 1600u32;
        let mut b = Vec::new();
        for part in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes()] {
            b.extend_from_slice(part);
        }
        for part in [&8000u32.to_le_bytes()[..], &16000u32.to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &data.to_le_bytes()] {
            b.extend_from_slice(part);
        }
        b.resize(b.len() + data as usize, 0);
        b
    }

    fn tree(root: &std::path::Path, files: &[&str]) {
        for f in files {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("dir");
            std::fs::write(&p, if f.ends_with(".wav") { wav() } else { b"x".to_vec() }).expect("file");
        }
    }

    /// The second sync of the same folder brings only the new file, into the bin that is there.
    #[test]
    fn a_second_sync_brings_only_what_is_new_into_the_same_bins() {
        let dir = tempfile::tempdir().expect("temp");
        let film = dir.path().join("Film");
        tree(&film, &["footage/a.wav", "audio/vo.wav", "edit.prproj", "notes.txt"]);
        let mut s = Session::new(std::sync::Arc::new(crate::FsServices));
        let path = film.to_string_lossy().into_owned();
        let first = s.execute(SYNC, json!({"path": path})).expect("first sync");
        assert_eq!(first["bins"].as_array().map(Vec::len), Some(3), "Film, footage, audio: {first}");
        assert!(first["errors"].to_string().contains("Premiere"), "{first}");
        let items = s.project.items.len();
        tree(&film, &["footage/b.wav"]);
        let again = s.execute(SYNC, json!({"path": path})).expect("second sync");
        assert_eq!(again["bins"].as_array().map(Vec::len), Some(0), "no bin made twice: {again}");
        assert!(again["known"].as_u64().is_some_and(|k| k >= 2), "{again}");
        assert!(s.project.items.len() > items, "the new file came in");
        let nothing = s.execute(SYNC, json!({"path": path})).expect("third sync");
        assert!(nothing["items"].as_array().is_some_and(Vec::is_empty), "nothing new, nothing imported: {nothing}");
    }
}
