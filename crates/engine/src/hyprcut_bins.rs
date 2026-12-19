//! Hyprcut: the start of an edit without the chores (Jesper Makes fork).
//!
//! **Kits.** A kit is a folder of media he uses in almost every film (his sound effects, his
//! logo sting). Every folder inside the kits folder is one kit. `hyprcut.kit.add` puts a kit in
//! the film in a bin of its name: the files that are not in the film yet, sub-folders as bins
//! inside it, one undo step. `hyprcut.kit.list` says which kits there are, `hyprcut.kit.home`
//! reads or moves the kits folder (kept in `tokigami-kits.json` in the data folder).
//!
//! **Sorting.** `hyprcut.bins.sort` files the media that lies loose at the top of the film into
//! Footage, Voice-over, Music, Sound effects, Graphics and Sound, and inside each into one bin per
//! folder the files come from. What he already put in a bin stays there. One undo step.
//!
//! One hook: `commands.rs` adds [`commands`] to the list.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use filmcraft_media::MediaKind;
use filmcraft_project::{Bin, BinEntry, BinId, ItemId, MediaRef, Project};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, str_p};
use crate::{Result, Session};

/// Where drives are mounted: a `kits` folder at the top of one of them is taken as the kits folder
/// when none is kept, so a house that keeps its kits on a drive finds them with no setting.
const MOUNTS: &str = "/mnt";
/// The kits folder's name, inside the data folder or at the top of a drive.
const KITS: &str = "kits";
const SETTINGS: &str = crate::hyprcut_settings::KITS;
/// Folders below a kit that are read.
const DEPTH: usize = 4;
/// A folder gets a bin of its own from this many files; fewer lie loose in the bin above.
const OWN_BIN: usize = 3;

fn spec(id: &'static str, label: &'static str, params: &'static str, journal: bool, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec("hyprcut.kit.add", "Add Kit", r#"{"name":str?,"folder":str?,"paths":[str]?}"#, true, kit_add),
        spec("hyprcut.kit.list", "List Kits", "{}", false, kit_list),
        spec("hyprcut.kit.home", "Kits Folder", r#"{"folder":str?}"#, false, kit_home),
        spec("hyprcut.bins.sort", "Sort Media into Bins", r#"{"all":bool?}"#, true, sort),
    ]
}

// ------------------------------------------------------------------ kits

/// One kit: a folder and the media files in it, sorted.
#[derive(Clone, Debug, PartialEq)]
pub struct Kit {
    pub name: String,
    pub folder: String,
    pub files: Vec<String>,
}

/// The kits folder, first of: the one `tokigami-kits.json` in `data_dir` names; a `kits` folder at
/// the top of a drive in `/mnt` (then kept in the setting, so the drives are asked only once);
/// `kits` in the data folder. Asks the drives: call it from a worker, never from the window.
pub fn home(data_dir: Option<&Path>) -> PathBuf {
    home_with(data_dir, Path::new(MOUNTS))
}

fn home_with(data_dir: Option<&Path>, mounts: &Path) -> PathBuf {
    let kept = data_dir
        .and_then(|d| crate::hyprcut_settings::read(d, SETTINGS).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("home").and_then(Value::as_str).map(PathBuf::from));
    if let Some(kept) = kept {
        return kept;
    }
    if let Some(found) = kits_on_a_drive(mounts) {
        if let Some(d) = data_dir {
            // Best effort: unkept, the drives are asked again next time, nothing worse.
            let _ = crate::hyprcut_settings::write(&d.join(SETTINGS), json!({"home": found}).to_string().as_bytes());
        }
        return found;
    }
    data_dir.map(Path::to_path_buf).or_else(own_data_dir).map_or_else(|| PathBuf::from(KITS), |d| d.join(KITS))
}

/// The first drive under `mounts`, by name, with a `kits` folder at its top.
fn kits_on_a_drive(mounts: &Path) -> Option<PathBuf> {
    let mut drives: Vec<PathBuf> = std::fs::read_dir(mounts).ok()?.flatten().map(|e| e.path()).filter(|p| !hidden(p)).collect();
    drives.sort();
    drives.into_iter().map(|d| d.join(KITS)).find(|k| k.is_dir())
}

/// Tokigami's data folder when the session has none (headless, no persistence).
fn own_data_dir() -> Option<PathBuf> {
    crate::hyprcut_data::data()
}

fn hidden(path: &Path) -> bool {
    path.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.'))
}

/// Every media file in `folder` and the folders below it, sorted. Asks the drive: call it from a
/// worker, never from the window.
pub fn media_in(folder: &Path) -> Vec<String> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for path in entries.flatten().map(|e| e.path()).filter(|p| !hidden(p)) {
            if path.is_dir() {
                if depth < DEPTH {
                    walk(&path, depth + 1, out);
                }
            } else if filmcraft_media::is_importable(&path) {
                out.push(path.to_string_lossy().into_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, 0, &mut out);
    out.sort();
    out
}

/// The kits in `home`: each folder that holds media, by name. Asks the drive: call it from a
/// worker, never from the window.
pub fn scan(home: &Path) -> Vec<Kit> {
    let Ok(entries) = std::fs::read_dir(home) else { return Vec::new() };
    let mut kits: Vec<Kit> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !hidden(p))
        .map(|p| Kit {
            name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            files: media_in(&p),
            folder: p.to_string_lossy().into_owned(),
        })
        .filter(|k| !k.files.is_empty())
        .collect();
    kits.sort_by_key(|k| k.name.to_lowercase());
    kits
}

/// The paths of every media file in the film.
pub fn film_paths(pr: &Project) -> HashSet<String> {
    pr.items.values().filter_map(|i| i.as_media()).filter_map(|m| if let MediaRef::File { path } = &m.media { Some(path.clone()) } else { None }).collect()
}

fn data_dir(s: &Session) -> Option<PathBuf> {
    s.persistence.as_ref().map(|p| p.data_dir.clone())
}

fn child_bin(parent: &Bin, name: &str) -> Option<BinId> {
    parent.children.iter().find_map(|c| match c {
        BinEntry::Bin(b) if b.name.eq_ignore_ascii_case(name) => Some(b.id),
        _ => None,
    })
}

/// The bin called `name` inside `parent` (the top of the film when None), made when missing.
fn bin_in(pr: &mut Project, parent: Option<BinId>, name: &str) -> BinId {
    let found = match parent {
        Some(p) => pr.root.find_bin(p).and_then(|b| child_bin(b, name)),
        None => child_bin(&pr.root, name),
    };
    found.unwrap_or_else(|| pr.add_bin(name, parent))
}

/// Every history entry made since the film was `before` becomes one step called `label`.
fn one_undo_step(s: &mut Session, before: &Arc<Project>, label: &str) {
    if let Some(first) = s.history.undo.iter().position(|u| Arc::ptr_eq(&u.1, before)) {
        s.history.undo.truncate(first + 1);
        if let Some(u) = s.history.undo.last_mut() {
            u.0 = label.to_string();
        }
    }
}

fn kit_add(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.kit.add";
    let folder = match (str_p(p, "folder"), str_p(p, "name")) {
        (Some(f), _) => PathBuf::from(f),
        (None, Some(n)) => home(data_dir(s).as_deref()).join(n),
        (None, None) => return Err(bad(CMD, "need `name` (a kit in the kits folder) or `folder`")),
    };
    let name = str_p(p, "name").map(str::to_string).or_else(|| folder.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let files: Vec<String> = match p.get("paths").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        None => media_in(&folder),
    };
    if files.is_empty() {
        return Err(bad(CMD, format!("no media files in {}", folder.display())));
    }
    let have = film_paths(&s.project);
    let new: Vec<&String> = files.iter().filter(|f| !have.contains(*f)).collect();
    let already = files.len() - new.len();
    if new.is_empty() {
        return Ok(json!({"kit": name, "added": 0, "already": already, "errors": []}));
    }
    // one group of files per folder below the kit's own
    let mut groups: BTreeMap<Vec<String>, Vec<&String>> = BTreeMap::new();
    for f in new {
        let below = Path::new(f)
            .parent()
            .and_then(|d| d.strip_prefix(&folder).ok())
            .map(|d| d.iter().map(|c| c.to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        groups.entry(below).or_default().push(f);
    }
    let before = Arc::clone(&s.project);
    let top = s.edit("Add Kit", |pr, _| Ok(bin_in(pr, None, &name)))?;
    let (mut added, mut errors) = (0, Vec::new());
    for (below, paths) in groups {
        let bin = if below.is_empty() { top } else { s.edit("Add Kit", |pr, _| Ok(below.iter().fold(top, |b, n| bin_in(pr, Some(b), n))))? };
        match s.execute("file.import", json!({"paths": paths, "bin": bin.0})) {
            Ok(r) => {
                added += r["items"].as_array().map_or(0, Vec::len);
                errors.extend(r["errors"].as_array().cloned().unwrap_or_default());
            }
            Err(e) => errors.push(json!(e.to_string())),
        }
    }
    one_undo_step(s, &before, "Add Kit");
    Ok(json!({"kit": name, "bin": top.0, "added": added, "already": already, "errors": errors}))
}

fn kit_list(s: &mut Session, _: &Value) -> Result<Value> {
    let home = home(data_dir(s).as_deref());
    let have = film_paths(&s.project);
    let kits: Vec<Value> = scan(&home)
        .iter()
        .map(|k| json!({"name": k.name, "folder": k.folder, "files": k.files.len(), "inFilm": k.files.iter().filter(|f| have.contains(*f)).count()}))
        .collect();
    Ok(json!({"home": home, "exists": home.is_dir(), "kits": kits}))
}

fn kit_home(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.kit.home";
    let dir = data_dir(s);
    if let Some(folder) = str_p(p, "folder") {
        let dir = dir.as_deref().ok_or_else(|| bad(CMD, "no data folder to keep the setting in"))?;
        if !Path::new(folder).is_absolute() {
            return Err(bad(CMD, "need the full path of the folder"));
        }
        crate::hyprcut_settings::write(&dir.join(SETTINGS), json!({"home": folder}).to_string().as_bytes())
            .map_err(|e| bad(CMD, format!("could not save the setting: {e}")))?;
    }
    let home = home(dir.as_deref());
    Ok(json!({"home": home, "exists": home.is_dir()}))
}

// ------------------------------------------------------------------ sorting

/// What a file is in a film, which is also the name of its bin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Footage,
    VoiceOver,
    Music,
    SoundEffects,
    Graphics,
    Sound,
}

impl Role {
    pub fn bin(self) -> &'static str {
        match self {
            Role::Footage => "Footage",
            Role::VoiceOver => "Voice-over",
            Role::Music => "Music",
            Role::SoundEffects => "Sound effects",
            Role::Graphics => "Graphics",
            Role::Sound => "Sound",
        }
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Voice-over, music or sound effects, when the words (of a track name or a path) say so.
fn sound_role(text: &str) -> Option<Role> {
    let w = words(text);
    let has = |names: &[&str]| w.iter().any(|x| names.contains(&x.as_str()));
    let pair = |a: &str, b: &[&str]| w.windows(2).any(|p| p[0] == a && b.contains(&p[1].as_str()));
    if has(&["vo", "voice", "voiceover", "narration", "tonewood"]) || pair("voice", &["over"]) {
        Some(Role::VoiceOver)
    } else if has(&["sfx", "soundfx", "foley", "ambience", "ambient"]) || pair("sound", &["effects", "effect", "fx"]) {
        Some(Role::SoundEffects)
    } else if has(&["music", "musik", "song", "songs", "soundtrack", "score"]) {
        Some(Role::Music)
    } else {
        None
    }
}

/// The role of a media file: sound by the tracks it lies on, then by the words in its path;
/// pictures by their kind and folder.
pub fn role(kind: MediaKind, path: &str, tracks: &[&str]) -> Role {
    let dir = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    match kind {
        MediaKind::AudioOnly => tracks
            .iter()
            .find_map(|t| sound_role(t))
            .or_else(|| sound_role(path))
            // a file from the music library, named by it, that says nothing else about itself
            .or_else(|| Path::new(path).file_name().is_some_and(|n| n.to_string_lossy().starts_with("ES_")).then_some(Role::Music))
            .unwrap_or(Role::Sound),
        MediaKind::Still | MediaKind::ImageSequence => Role::Graphics,
        _ if words(&dir).iter().any(|w| ["graphics", "cards", "titles", "animations"].contains(&w.as_str())) => Role::Graphics,
        _ => Role::Footage,
    }
}

/// For each item of one role, the name of the folder bin it goes in (None: loose in the role's
/// bin). `keep` are folder bins that are there already and so take files however few.
fn folder_bins(dirs: &[(ItemId, String)], keep: &HashSet<String>) -> HashMap<ItemId, Option<String>> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, d) in dirs {
        *count.entry(d.as_str()).or_default() += 1;
    }
    let last = |d: &str| Path::new(d).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.to_string());
    // two folders of the same name are told apart by the folder above them
    let mut same: HashMap<String, usize> = HashMap::new();
    for d in count.keys() {
        *same.entry(last(d).to_lowercase()).or_default() += 1;
    }
    let name = |d: &str| {
        let own = last(d);
        match Path::new(d).parent().filter(|_| same.get(&own.to_lowercase()).is_some_and(|n| *n > 1)) {
            Some(above) => format!("{} / {own}", last(&above.to_string_lossy())),
            None => own,
        }
    };
    let split = count.len() > 1;
    dirs.iter()
        .map(|(id, d)| {
            let n = name(d);
            let own = keep.contains(&n.to_lowercase()) || (split && count.get(d.as_str()).is_some_and(|c| *c >= OWN_BIN));
            (*id, own.then_some(n))
        })
        .collect()
}

fn sort(s: &mut Session, p: &Value) -> Result<Value> {
    let all = p.get("all").and_then(Value::as_bool).unwrap_or(false);
    let pr = &s.project;
    // the audio tracks each item lies on, in every sequence
    let mut on: HashMap<ItemId, Vec<&str>> = HashMap::new();
    for q in pr.sequences().filter_map(|i| i.as_sequence()) {
        for t in &q.audio_tracks {
            for it in &t.items {
                on.entry(it.item).or_default().push(t.name.as_str());
            }
        }
    }
    let loose: Vec<ItemId> = if all {
        pr.items.keys().copied().collect()
    } else {
        pr.root.children.iter().filter_map(|c| if let BinEntry::Item(id) = c { Some(*id) } else { None }).collect()
    };
    let mut by_role: BTreeMap<Role, Vec<(ItemId, String)>> = BTreeMap::new();
    for id in loose {
        let Some(m) = pr.item(id).and_then(|i| i.as_media()) else { continue };
        let MediaRef::File { path } = &m.media else { continue };
        let r = role(m.info.kind, path, on.get(&id).map_or(&[][..], Vec::as_slice));
        let dir = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        by_role.entry(r).or_default().push((id, dir));
    }
    if by_role.is_empty() {
        return Ok(json!({"moved": 0, "bins": {}}));
    }
    let report: serde_json::Map<String, Value> = by_role.iter().map(|(r, v)| (r.bin().to_string(), json!(v.len()))).collect();
    let moved = s.edit("Sort Media into Bins", |pr, _| {
        let mut moved = 0;
        for (r, items) in &by_role {
            let top = bin_in(pr, None, r.bin());
            let keep: HashSet<String> = pr
                .root
                .find_bin(top)
                .map(|b| b.children.iter().filter_map(|c| if let BinEntry::Bin(b) = c { Some(b.name.to_lowercase()) } else { None }).collect())
                .unwrap_or_default();
            let mut to: BTreeMap<Option<String>, Vec<ItemId>> = BTreeMap::new();
            for (id, folder) in folder_bins(items, &keep) {
                to.entry(folder).or_default().push(id);
            }
            for (folder, mut ids) in to {
                ids.sort();
                let bin = folder.map_or(top, |n| bin_in(pr, Some(top), &n));
                moved += pr.move_to_bin(&ids, Some(bin)).unwrap_or(0);
            }
        }
        Ok(moved)
    })?;
    Ok(json!({"moved": moved, "bins": report}))
}

#[cfg(test)]
mod tests {
    use filmcraft_media::MediaSource;
    use filmcraft_project::{ItemKind, Label, MediaClip};

    use super::*;

    /// A data folder and a mount root with two drives, one of them holding `kits`.
    fn kits_world() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let mounts = root.path().join("mnt");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(mounts.join("alpha")).unwrap();
        std::fs::create_dir_all(mounts.join("media").join(KITS)).unwrap();
        (root, data, mounts)
    }

    #[test]
    fn a_kits_folder_on_a_drive_is_found_and_kept() {
        let (_root, data, mounts) = kits_world();
        let found = home_with(Some(&data), &mounts);
        assert_eq!(found, mounts.join("media").join(KITS));
        // kept: with the drive gone the setting still names it, so the drives are not asked again
        std::fs::remove_dir_all(&mounts).unwrap();
        assert_eq!(home_with(Some(&data), &mounts), found);
    }

    #[test]
    fn a_kept_kits_folder_beats_one_on_a_drive() {
        let (_root, data, mounts) = kits_world();
        std::fs::write(data.join(SETTINGS), json!({"home": "/elsewhere/kits"}).to_string()).unwrap();
        assert_eq!(home_with(Some(&data), &mounts), PathBuf::from("/elsewhere/kits"));
    }

    #[test]
    fn with_no_kits_anywhere_they_go_in_the_data_folder() {
        let (_root, data, mounts) = kits_world();
        std::fs::remove_dir_all(mounts.join("media")).unwrap();
        assert!(home_with(Some(&data), &mounts).starts_with(&data));
        assert!(!data.join(SETTINGS).exists(), "a default is not written down");
    }

    fn add(s: &mut Session, path: &str, kind: MediaKind) -> ItemId {
        let src = filmcraft_media::generators::GeneratorSource::new(
            filmcraft_media::Generator::Demo(filmcraft_media::DemoScene::ALL[0]),
            64,
            36,
            filmcraft_time::FrameRate::FPS_24,
            filmcraft_time::FrameRate::FPS_24.tick_of(24),
        );
        let mut info = src.info().clone();
        info.kind = kind;
        let clip = MediaClip {
            media: MediaRef::File { path: path.into() },
            info,
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            proxy_made_from: None,
            identity: None,
            last_read: None,
        };
        let name = Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        s.edit("add", |pr, _| Ok(pr.add_item(&name, Label::Iris, ItemKind::Media(Box::new(clip)), None))).unwrap()
    }

    /// Bin names from the top of the film down to the item.
    fn place(pr: &Project, id: ItemId) -> Vec<String> {
        fn walk(b: &Bin, id: ItemId, path: &mut Vec<String>) -> bool {
            for c in &b.children {
                match c {
                    BinEntry::Item(i) if *i == id => return true,
                    BinEntry::Bin(sub) => {
                        path.push(sub.name.clone());
                        if walk(sub, id, path) {
                            return true;
                        }
                        path.pop();
                    }
                    BinEntry::Item(_) => {}
                }
            }
            false
        }
        let mut path = Vec::new();
        assert!(walk(&pr.root, id, &mut path), "the item is still in the film");
        path
    }

    #[test]
    fn a_sound_file_is_what_its_track_or_its_path_says() {
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/film/hyprcut/media/draft2.wav", &["TEMP MUSIC"]), Role::Music);
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/2-sound/vo/tonewood/ch01/line-03.wav", &[]), Role::VoiceOver);
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/music/a.wav", &["VO"]), Role::VoiceOver, "the track he put it on beats the folder");
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/Epidemic Sound/SFX/ES_Campfire.mp3", &[]), Role::SoundEffects);
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/woodworking sound effects/saw.wav", &[]), Role::SoundEffects);
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/dump/ES_Quiet Morning - Someone.mp3", &[]), Role::Music);
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/dump/take.wav", &[]), Role::Sound, "unknown sound is not guessed at");
        assert_eq!(role(MediaKind::AudioOnly, "/mnt/x/devotion/take.wav", &[]), Role::Sound, "`vo` inside a word is not voice-over");
        assert_eq!(role(MediaKind::Movie, "/mnt/x/3-art/graphics/map/map.mp4", &[]), Role::Graphics);
        assert_eq!(role(MediaKind::Movie, "/mnt/x/cabin/Lumix s5/P100.MOV", &["Clip sound"]), Role::Footage);
        assert_eq!(role(MediaKind::Still, "/mnt/x/cabin/Lumix s5/P100.jpg", &[]), Role::Graphics);
    }

    #[test]
    fn sort_files_loose_media_by_role_and_folder_and_leaves_his_own_bins_alone() {
        let mut s = Session::default();
        let s5: Vec<ItemId> = (0..3).map(|i| add(&mut s, &format!("/mnt/n/cabin/Lumix s5/P{i}.MOV"), MediaKind::Movie)).collect();
        let drone = add(&mut s, "/mnt/n/cabin/dji/D1.MP4", MediaKind::Movie);
        let vo = add(&mut s, "/mnt/s/film/vo/line.wav", MediaKind::AudioOnly);
        let mine = add(&mut s, "/mnt/n/cabin/Lumix s5/keep.MOV", MediaKind::Movie);
        let own = s.execute("file.newBin", json!({"name": "selects"})).unwrap()["bin"].as_u64().unwrap();
        s.execute("project.moveToBin", json!({"items": [mine.0], "bin": own})).unwrap();
        let seq = s.execute("file.newSequence", json!({"name": "cut"})).unwrap()["sequence"].as_u64().unwrap();
        let before = Arc::clone(&s.project);

        let r = s.execute("hyprcut.bins.sort", json!({})).unwrap();
        assert_eq!(r["moved"], 5);
        for id in &s5 {
            assert_eq!(place(&s.project, *id), ["Footage", "Lumix s5"], "a folder with several files is a bin of its own");
        }
        assert_eq!(place(&s.project, drone), ["Footage"], "a lone file lies loose in its role's bin");
        assert_eq!(place(&s.project, vo), ["Voice-over"]);
        assert_eq!(place(&s.project, mine), ["selects"], "what he binned himself stays");
        assert!(place(&s.project, ItemId(seq)).is_empty(), "the sequence stays at the top");

        // a later file from the same folder joins the bin that is there, and nothing doubles
        let late = add(&mut s, "/mnt/n/cabin/Lumix s5/P9.MOV", MediaKind::Movie);
        s.execute("hyprcut.bins.sort", json!({})).unwrap();
        assert_eq!(place(&s.project, late), ["Footage", "Lumix s5"]);
        let tops = s.project.root.children.iter().filter(|c| matches!(c, BinEntry::Bin(b) if b.name == "Footage")).count();
        assert_eq!(tops, 1, "the second sort reuses the bins of the first");
        assert_eq!(s.execute("hyprcut.bins.sort", json!({})).unwrap()["moved"], 0, "nothing loose, nothing moved");

        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.project.root == before.root, "one undo per sort (and one for the late file) gives the film back as it was");
    }

    #[test]
    fn two_folders_of_one_name_get_bins_told_apart() {
        let dirs: Vec<(ItemId, String)> =
            (0..6).map(|i| (ItemId(i), if i < 3 { "/mnt/a/sawhorse/drone".to_string() } else { "/mnt/a/loft/drone".to_string() })).collect();
        let bins = folder_bins(&dirs, &HashSet::new());
        assert_eq!(bins[&ItemId(0)].as_deref(), Some("sawhorse / drone"));
        assert_eq!(bins[&ItemId(5)].as_deref(), Some("loft / drone"));
    }

    #[test]
    fn a_kit_lands_in_its_bin_once_with_its_folders_as_one_undo() {
        let dir = crate::media_test_util::tmp_dir("kit");
        let kit = dir.join("Sound effects");
        std::fs::create_dir_all(kit.join("whooshes")).unwrap();
        for f in ["pop.wav", "whooshes/fast.wav", "whooshes/slow.wav"] {
            std::fs::write(kit.join(f), crate::previews::write_wav_f32(&[0.0; 4800], 48_000)).unwrap();
        }
        std::fs::write(kit.join("notes.txt"), "not media").unwrap();
        std::fs::create_dir_all(dir.join("empty")).unwrap();

        let kits = scan(&dir);
        assert_eq!(kits.len(), 1, "a folder without media is no kit");
        assert_eq!(kits[0].files.len(), 3);

        let mut s = Session::default();
        let before = Arc::clone(&s.project);
        let folder = kit.to_string_lossy().into_owned();
        let r = s.execute("hyprcut.kit.add", json!({"folder": folder})).unwrap();
        assert_eq!((r["added"].as_u64(), r["errors"].as_array().map(Vec::len)), (Some(3), Some(0)), "{r}");
        let at = |s: &Session, file: &str| {
            let path = kit.join(file).to_string_lossy().into_owned();
            let id = s.project.items.values().find(|i| matches!(i.as_media().map(|m| &m.media), Some(MediaRef::File { path: p }) if *p == path)).unwrap().id;
            place(&s.project, id)
        };
        assert_eq!(at(&s, "pop.wav"), ["Sound effects"]);
        assert_eq!(at(&s, "whooshes/fast.wav"), ["Sound effects", "whooshes"]);

        let again = s.execute("hyprcut.kit.add", json!({"folder": folder})).unwrap();
        assert_eq!((again["added"].as_u64(), again["already"].as_u64()), (Some(0), Some(3)), "a second click adds nothing twice");
        assert_eq!(s.project.items.len(), 3);

        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.project.root == before.root && s.project.items.is_empty(), "one undo takes the whole kit out");
        assert!(
            s.execute("hyprcut.kit.add", json!({"folder": dir.join("empty").to_string_lossy()})).is_err(),
            "an empty kit is an error, not a silent success"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
