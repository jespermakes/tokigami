//! Tokigami's quick import (Jesper Makes fork, 19 Dec 2026): the choices the window shows besides
//! its list, so nobody is left in it with one file at a time. Import the whole folder, mark folders
//! and files, mark all or none of what is listed, show one kind of file; each on a key, a click
//! and a command (`filmcraft_engine::hyprcut_import_window`). After an import the status says what
//! came in, into which bins, and what was left out and why.
//!
//! What a folder holds, all the way down, is counted by a worker: on a sleeping network drive
//! the walk can take seconds, and the window never waits for it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Align2, Rect, Sense, pos2, vec2};
use serde_json::Value;

use crate::hyprcut::{Palette, Tokens};
use crate::hyprcut_import::Found;

/// Which files the list shows. Folders always show, so the way down is never hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Video,
    Audio,
    Stills,
}

impl Kind {
    pub const EVERY: [Kind; 4] = [Kind::All, Kind::Video, Kind::Audio, Kind::Stills];

    /// The command's word for it (`hyprcut.import.kind {"kind": ...}`).
    pub fn word(self) -> &'static str {
        filmcraft_engine::hyprcut_import_window::KINDS[self as usize]
    }

    pub fn from_word(w: &str) -> Option<Kind> {
        Kind::EVERY.into_iter().find(|k| k.word() == w)
    }

    pub fn next(self) -> Kind {
        Kind::EVERY[(self as usize + 1) % Kind::EVERY.len()]
    }

    pub fn label(self) -> String {
        match self {
            Kind::All => tl!("all").to_string(),
            Kind::Video => tl!("video").to_string(),
            Kind::Audio => tl!("audio").to_string(),
            Kind::Stills => tl!("stills").to_string(),
        }
    }

    /// The kind of file `path` is, by its extension; `None` for anything else (a cut from
    /// another editor, a project).
    pub fn of(path: &str) -> Option<Kind> {
        let ext = Path::new(path).extension()?.to_string_lossy().to_lowercase();
        let has = |list: &[&str]| list.contains(&ext.as_str());
        if has(filmcraft_media::VIDEO_EXTENSIONS) {
            Some(Kind::Video)
        } else if has(filmcraft_media::AUDIO_EXTENSIONS) {
            Some(Kind::Audio)
        } else if has(filmcraft_media::STILL_EXTENSIONS) {
            Some(Kind::Stills)
        } else {
            None
        }
    }

    /// Whether the list shows `f` while this kind is chosen.
    pub fn shows(self, f: &Found) -> bool {
        self == Kind::All || f.dir || Kind::of(&f.path) == Some(self)
    }
}

/// What a folder holds all the way down: what a whole-folder import brings in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Folders below it that hold media (each becomes a bin).
    pub folders: usize,
    pub video: usize,
    pub audio: usize,
    pub stills: usize,
    /// Premiere projects: a folder import leaves them out.
    pub projects: usize,
    /// Clips that are in the film already: a sync leaves them be.
    pub known: usize,
    /// The walk stopped at its limit: there may be more.
    pub more: bool,
}

impl Held {
    pub fn clips(&self) -> usize {
        self.video + self.audio + self.stills
    }

    /// The clips a sync would bring in: those not in the film yet.
    pub fn fresh(&self) -> usize {
        self.clips().saturating_sub(self.known)
    }

    /// "214 clips in 6 folders, 12 new", or that all are in the film: for a line that is short.
    pub fn short(&self) -> String {
        let full = self.text();
        full.split(" · ").next().unwrap_or(&full).to_string()
    }

    /// "214 clips in 6 folders, 12 new · 120 video, 40 audio, 54 stills · 3 Premiere projects left out".
    pub fn text(&self) -> String {
        if self.clips() == 0 {
            return tl!("no media in it").to_string();
        }
        if self.fresh() == 0 {
            return tlf!("all {n} clips are in the film already", n = self.clips());
        }
        let plus = if self.more { "+" } else { "" };
        let clips = if self.clips() == 1 { tl!("1 clip").to_string() } else { tlf!("{n} clips", n = format!("{}{plus}", self.clips())) };
        let mut out = match self.folders {
            0 => clips,
            1 => tlf!("{clips} in 1 folder", clips = clips),
            n => tlf!("{clips} in {n} folders", clips = clips, n = n),
        };
        if self.known > 0 {
            out = tlf!("{held}, {n} new", held = out, n = self.fresh());
        }
        let parts: Vec<String> = [(self.video, tl!("video")), (self.audio, tl!("audio")), (self.stills, tl!("stills"))]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, w)| format!("{n} {w}"))
            .collect();
        if parts.len() > 1 {
            out = format!("{out} · {}", parts.join(", "));
        }
        if self.projects > 0 {
            out = format!("{out} · {}", tlf!("{n} Premiere projects left out", n = self.projects));
        }
        out
    }
}

/// Most folders a count walks, and how deep: the engine's folder import stops at the same.
const MAX_FOLDERS: usize = 4096;
const MAX_DEPTH: usize = 32;

/// Count what `dir` holds, all the way down, and how much of it is in the film (`known`). Runs on
/// a worker. `go` says whether to keep going.
pub fn count(dir: &Path, known: &HashSet<String>, go: &dyn Fn() -> bool) -> Held {
    let mut held = Held::default();
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = std::collections::VecDeque::from([(dir.to_path_buf(), 0)]);
    let mut walked = 0usize;
    while let Some((at, depth)) = queue.pop_front() {
        if !go() {
            break;
        }
        walked += 1;
        if walked > MAX_FOLDERS {
            held.more = true;
            break;
        }
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        let mut media_here = false;
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = e.path();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir()) || (e.file_type().is_ok_and(|t| t.is_symlink()) && path.is_dir());
            if is_dir {
                if depth < MAX_DEPTH {
                    queue.push_back((path, depth + 1));
                }
                continue;
            }
            let p = path.to_string_lossy();
            if Kind::of(&p).is_some() && known.contains(p.as_ref()) {
                held.known += 1;
            }
            match Kind::of(&p) {
                Some(Kind::Video) => held.video += 1,
                Some(Kind::Audio) => held.audio += 1,
                Some(Kind::Stills) => held.stills += 1,
                _ if filmcraft_engine::hyprcut_relink::is_premiere(&p) => held.projects += 1,
                _ => continue,
            }
            media_here = true;
        }
        if media_here && depth > 0 {
            held.folders += 1;
        }
    }
    held
}

/// The counts asked for, one folder at a time: only the answer to the latest ask is kept, and a
/// walk of a folder the window has left stops at its next folder.
#[derive(Default)]
pub struct Counting {
    want: u64,
    dir: Option<PathBuf>,
    got: Option<Held>,
}

impl Counting {
    /// What `dir` holds, once counted; asks a worker the first time.
    pub fn of(slot: &Arc<Mutex<Counting>>, dir: &Path, known: &HashSet<String>, ctx: &egui::Context) -> Option<Held> {
        let Ok(mut c) = slot.lock() else { return None };
        if c.dir.as_deref() == Some(dir) {
            return c.got.clone();
        }
        c.want += 1;
        c.dir = Some(dir.to_path_buf());
        c.got = None;
        let (id, dir, slot, ctx, known) = (c.want, dir.to_path_buf(), slot.clone(), ctx.clone(), known.clone());
        drop(c);
        let _ = std::thread::Builder::new().name("hyprcut-import-count".into()).spawn(move || {
            let live = || slot.lock().is_ok_and(|c| c.want == id);
            let held = count(&dir, &known, &live);
            if let Ok(mut c) = slot.lock()
                && c.want == id
            {
                c.got = Some(held);
            }
            ctx.request_repaint();
        });
        None
    }

    /// Stop any walk: the window closed.
    pub fn stop(slot: &Arc<Mutex<Counting>>) {
        if let Ok(mut c) = slot.lock() {
            c.want += 1;
            c.dir = None;
        }
    }
}

/// A size short and never "0 MB": bytes, KB, MB, GB.
pub fn size_text(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.0} KB", b / K)
    } else if b < K * K * K {
        format!("{:.0} MB", b / (K * K))
    } else {
        format!("{:.1} GB", b / (K * K * K))
    }
}

/// What the status says after a sync (folders): how many clips came in, into which bins (the
/// folders' own names, and how many new bins inside them), how many were in the film already,
/// and what was left out and why.
pub fn folders_said(r: Result<Value, String>, tops: &[String], placed_asked: bool) -> String {
    let v = match r {
        Err(e) => return e,
        Ok(v) => v,
    };
    let got = v.get("items").and_then(Value::as_array).map_or(0, Vec::len);
    let bins = v.get("bins").and_then(Value::as_array).map_or(0, Vec::len);
    let known = v.get("known").and_then(Value::as_u64).unwrap_or(0);
    let errs: Vec<&str> = v.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let clips = if got == 1 { tl!("1 new clip").to_string() } else { tlf!("{n} new clips", n = got) };
    let shown: Vec<&str> = tops.iter().take(3).map(String::as_str).collect();
    let mut names = shown.join(", ");
    if tops.len() > shown.len() {
        names = tlf!("{names} and {n} more", names = names, n = tops.len() - shown.len());
    }
    let mut out = match (got, bins) {
        (0, _) => tlf!("Nothing new in {names}", names = names),
        (_, 0) => tlf!("Imported {clips} into {names}", clips = clips, names = names),
        (_, 1) => tlf!("Imported {clips} into {names} (1 new bin)", clips = clips, names = names),
        (_, n) => tlf!("Imported {clips} into {names} ({n} new bins)", clips = clips, names = names, n = n),
    };
    if known > 0 {
        out = format!("{out}; {}", tlf!("{n} already in the film", n = known));
    }
    if placed_asked {
        out = format!("{out} ({})", tl!("folders go into bins; nothing put on the timeline"));
    }
    if errs.is_empty() { out } else { format!("{out}; {}", errs.join("; ")) }
}

/// One choice drawn as a button with its key: `label  key`. `lit` draws it filled (the main
/// choice, or the kind that is on); `on` false draws it dim and it takes no click.
pub struct Chip<'a> {
    pub id: &'static str,
    pub label: &'a str,
    pub key: &'a str,
    pub lit: bool,
    pub on: bool,
}

impl Chip<'_> {
    /// Draw it in `r`; true when clicked.
    pub fn show(&self, ui: &mut egui::Ui, auto: &mut crate::automation::Registry, r: Rect, pal: &Palette) -> bool {
        let hit = ui.interact(r, egui::Id::unique(("hyprcut-import-chip", self.id)), if self.on { Sense::click() } else { Sense::hover() });
        let name = if self.key.is_empty() { self.label.to_string() } else { format!("{} ({})", self.label, self.key) };
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, self.on, &name));
        auto.add(&format!("import.choice.{}", self.id), r, &name);
        let p = ui.painter();
        let fill = if self.lit {
            pal.accent
        } else if hit.hovered() && self.on {
            pal.sel
        } else {
            pal.raise
        };
        p.rect_filled(r, 0.0, fill);
        let (fg, kfg) = if self.lit {
            (pal.tile, pal.tile)
        } else if self.on {
            (pal.text, pal.soft)
        } else {
            (pal.dim, pal.dim)
        };
        let clip = p.with_clip_rect(r.shrink(1.0));
        clip.text(pos2(r.min.x + 9.0, r.center().y), Align2::LEFT_CENTER, self.label, Tokens::ui(12.0), fg);
        if !self.key.is_empty() {
            clip.text(pos2(r.max.x - 8.0, r.center().y), Align2::RIGHT_CENTER, self.key, Tokens::mono(10.5), kfg);
        }
        self.on && hit.clicked()
    }

    /// How wide it needs to be.
    pub fn width(&self, ui: &egui::Ui) -> f32 {
        let w = |t: &str, f: egui::FontId| ui.painter().layout_no_wrap(t.to_string(), f, egui::Color32::WHITE).size().x;
        w(self.label, Tokens::ui(12.0)) + if self.key.is_empty() { 0.0 } else { 12.0 + w(self.key, Tokens::mono(10.5)) } + 18.0
    }
}

/// Lay `chips` out left to right along `line`;
/// one that does not fit is left out. Returns the index of the one clicked.
#[must_use]
pub fn row(ui: &mut egui::Ui, auto: &mut crate::automation::Registry, chips: &[Chip<'_>], line: Rect, pal: &Palette) -> Option<usize> {
    let (mut x, top, h, right) = (line.min.x, line.min.y, line.height(), line.max.x);
    let mut clicked = None;
    for (i, c) in chips.iter().enumerate() {
        let w = c.width(ui);
        if x + w > right {
            break;
        }
        if c.show(ui, auto, at(x, top, w, h), pal) {
            clicked = Some(i);
        }
        x += w + 6.0;
    }
    clicked
}

/// A rect `w` wide at `x` on the line `[top, top + h]`.
pub fn at(x: f32, top: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, top), vec2(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picker showed a 60 KB Premiere project as "0 MB".
    #[test]
    fn small_files_show_in_kb_not_as_zero_mb() {
        let small = size_text(60_251);
        assert!(small.ends_with("KB") && !small.starts_with('0'), "{small}");
        assert!(size_text(5 * 1_048_576).ends_with("MB"));
        assert!(size_text(300).ends_with(" B"));
        assert!(size_text(5 * 1024 * 1024 * 1024).ends_with("GB"));
    }

    #[test]
    fn a_folder_count_reaches_every_sub_folder_and_tells_projects_apart() {
        let root = tempfile::tempdir().expect("temp dir");
        for (dir, file) in
            [("footage", "a.mp4"), ("footage/day2", "b.mov"), ("audio", "vo.wav"), ("stills", "s.png"), ("", "edit.prproj"), ("notes", "todo.txt")]
        {
            let d = root.path().join(dir);
            std::fs::create_dir_all(&d).expect("dir");
            std::fs::write(d.join(file), b"x").expect("file");
        }
        let known = HashSet::from([root.path().join("audio/vo.wav").to_string_lossy().into_owned()]);
        let held = count(root.path(), &known, &|| true);
        assert_eq!((held.video, held.audio, held.stills, held.projects), (2, 1, 1, 1));
        assert_eq!(held.fresh(), 3, "what is in the film already is not new");
        // the folders that hold media become bins; one with none does not
        assert_eq!(held.folders, 4);
        assert!(held.text().contains("left out"));
    }

    #[test]
    fn the_status_after_a_folder_import_names_the_bins_and_what_was_left_out() {
        let r = Ok(serde_json::json!({"items": [1, 2, 3], "bins": [10, 11], "known": 40, "errors": ["1 Premiere project in the folders left out"]}));
        let said = folders_said(r, &["MyFilm".into()], false);
        assert!(
            said.contains("3 new clips") && said.contains("MyFilm") && said.contains("2 new bins") && said.contains("40 already") && said.contains("Premiere"),
            "{said}"
        );
        let none = folders_said(Ok(serde_json::json!({"items": [], "bins": [], "known": 9})), &["MyFilm".into()], false);
        assert!(none.contains("Nothing new"), "{none}");
    }

    #[test]
    fn a_kind_shows_its_files_and_every_folder() {
        let f = |p: &str, dir: bool| Found { path: p.into(), key: p.into(), modified: None, size: 0, dir };
        assert!(Kind::Audio.shows(&f("/a/vo.wav", false)));
        assert!(!Kind::Audio.shows(&f("/a/shot.mp4", false)));
        assert!(Kind::Audio.shows(&f("/a/footage", true)));
    }
}
