//! Hyprcut: finding the footage of a film saved on another machine (Jesper Makes fork).
//!
//! A Premiere project saved on Windows names its media `\\host\share\folder\clip.mp4`,
//! `C:\Users\name\Desktop\take.wav` or `W:\Jobs\clip.mov`: none of that is a path on Linux. These
//! rules find the file on this machine, for any user, and say how each one was found. Nothing is
//! guessed silently: every path that was mapped by a guess carries that guess in its answer, and
//! what is still missing is listed with the path the project saved.
//!
//! In order, for each saved path:
//! 1. the path as saved, when it is a path here;
//! 2. the project-relative path the project kept (`RelativePath`, resolved by `craft-prproj`);
//! 3. a Windows root (`\\host\share` or `X:`) mapped onto a folder the user picked for this
//!    project (remembered per project in `tokigami-premiere-folders.json` in the data folder);
//! 4. a first guess for that root: a folder named like the share, or a folder that holds the rest
//!    of the path, under `/mnt`, `/media`, `/run/media/$USER` and the home folder; `Users\name\`
//!    is tried as the home folder. A guess is taken only when it finds files, and it is reported;
//! 5. the file name in the project's own folder tree, when every file of that name there is one
//!    size (copies of one file);
//! 6. missing.
//!
//! The drive is asked only through the `exists` and `size` closures and [`index`], so all of it
//! runs on a worker; the tests run it on a pretend drive.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The memory of picked folders, in the data folder.
pub const MEMORY_FILE: &str = crate::hyprcut_settings::PREMIERE_FOLDERS;
/// Files a folder search reads at most.
pub const SEARCH_LIMIT: usize = 200_000;
/// Files read in the project's own folder at most.
const BESIDE_LIMIT: usize = 20_000;
/// Saved paths per root tried when scoring a guess.
const GUESS_SAMPLES: usize = 24;

/// Whether `path` names a Premiere project (by its extension).
pub fn is_premiere(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("prproj"))
}

/// A Windows path cut into its root (`\\host\share` or `X:`) and the folders and file below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinPath {
    /// How the root is shown: `\\host\share` or `X:`.
    pub root: String,
    /// The share name (`share` of `\\host\share`), none for a drive letter.
    pub share: Option<String>,
    pub rest: Vec<String>,
}

impl WinPath {
    /// The key a root is remembered under: lower case, so `\\HOST\Share` and `\\host\share` are one.
    pub fn key(&self) -> String {
        self.root.to_lowercase()
    }
    /// `folder` with the rest of the path below it.
    pub fn under(&self, folder: &Path) -> PathBuf {
        self.rest.iter().fold(folder.to_path_buf(), |p, s| p.join(s))
    }
    pub fn file_name(&self) -> &str {
        self.rest.last().map_or("", String::as_str)
    }
}

/// Read `saved` as a Windows path, also in the spellings tools turn it into
/// (`\\?\UNC\host\share`, `//host/share`, `/UNC/host/share`, `X:/`). None for anything else.
pub fn parse_windows(saved: &str) -> Option<WinPath> {
    let s = saved.trim();
    let parts = |t: &str| t.split(['\\', '/']).filter(|p| !p.is_empty() && *p != ".").map(str::to_string).collect::<Vec<_>>();
    let share = |t: &str| {
        let p = parts(t);
        (p.len() >= 3).then(|| WinPath { root: format!(r"\\{}\{}", p[0], p[1]), share: Some(p[1].clone()), rest: p[2..].to_vec() })
    };
    let lower = s.to_ascii_lowercase();
    if lower.starts_with(r"\\?\unc\") {
        return share(&s[8..]);
    }
    if let Some(t) = s.strip_prefix(r"\\?\") {
        return parse_windows(t);
    }
    if s.starts_with(r"\\") || s.starts_with("//") {
        return share(&s[2..]);
    }
    if lower.starts_with("/unc/") {
        return share(&s[5..]);
    }
    let b = s.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') {
        let rest = parts(&s[3..]);
        return (!rest.is_empty()).then(|| WinPath { root: format!("{}:", (b[0] as char).to_ascii_uppercase()), share: None, rest });
    }
    None
}

/// The file name of any saved path, Windows or not.
pub fn file_name_of(saved: &str) -> &str {
    saved.rsplit(['/', '\\']).next().unwrap_or(saved)
}

/// How one saved path was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    AsSaved,
    ProjectRelative,
    /// Under the folder the user picked for this root.
    Picked {
        root: String,
        folder: String,
    },
    /// Under a folder guessed for this root; the guess is reported.
    Guessed {
        root: String,
        folder: String,
    },
    /// By file name in the project's own folder.
    BesideProject,
    /// By file name in a folder the user searched.
    Searched {
        folder: String,
    },
}

impl How {
    pub fn text(&self) -> String {
        match self {
            How::AsSaved => "as saved".into(),
            How::ProjectRelative => "beside the project, where it was saved".into(),
            How::Picked { root, folder } => format!("{root} is {folder} (picked)"),
            How::Guessed { root, folder } => format!("{root} is {folder} (guessed)"),
            How::BesideProject => "by name in the project's folder".into(),
            How::Searched { folder } => format!("by name in {folder}"),
        }
    }
}

/// The answer for one saved path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    At { file: String, how: How },
    Missing { why: String },
}

/// The files under `root` whose lower-case name is in `wanted`, by that name, with their sizes
/// (breadth first over at most `limit` files, hidden files and folders left out, folder links not
/// followed). Only the wanted files are asked for their size: on a network drive each ask counts.
pub fn index(root: &Path, limit: usize, wanted: &std::collections::HashSet<String>) -> HashMap<String, Vec<(String, u64)>> {
    let mut out: HashMap<String, Vec<(String, u64)>> = HashMap::new();
    for (name, paths) in crate::relink::index_folder(root, limit).into_iter().filter(|(n, _)| wanted.contains(n)) {
        let sized = paths.into_iter().filter_map(|p| std::fs::metadata(&p).ok().map(|m| (p.to_string_lossy().into_owned(), m.len())));
        out.entry(name).or_default().extend(sized);
    }
    out
}

/// The one file of `name` in `index`. Several files of that name are refused, with their paths,
/// whatever their sizes: two of one size are not proof of a copy (two cards' `C0001.MP4` of the
/// same length can match to the byte), and a wrong link is worse than a missing one.
pub fn by_name(index: &HashMap<String, Vec<(String, u64)>>, name: &str) -> Result<String, String> {
    let Some(hits) = index.get(&name.to_lowercase()).filter(|h| !h.is_empty()) else { return Err("not found".into()) };
    let mut paths: Vec<&String> = hits.iter().map(|h| &h.0).collect();
    paths.sort();
    paths.dedup();
    match paths.as_slice() {
        [one] => Ok((*one).clone()),
        many => {
            const SHOWN: usize = 5;
            let mut list = many.iter().take(SHOWN).map(|p| p.as_str()).collect::<Vec<_>>().join(", ");
            if many.len() > SHOWN {
                list.push_str(&format!(" and {} more", many.len() - SHOWN));
            }
            Err(format!("{} files named {name}: {list}; search the folder that holds the right one", many.len()))
        }
    }
}

/// Folders a root may be guessed under: each folder in `/mnt`, `/media`, `/media/$USER`,
/// `/run/media/$USER`, the home folder and each folder in it, then those places themselves.
pub fn guess_bases(home: Option<&Path>, list: &dyn Fn(&Path) -> Vec<PathBuf>) -> Vec<PathBuf> {
    let user = home.and_then(|h| h.file_name()).map(|n| n.to_string_lossy().into_owned());
    let mut tops: Vec<PathBuf> = vec![PathBuf::from("/mnt"), PathBuf::from("/media")];
    if let Some(u) = &user {
        tops.push(Path::new("/media").join(u));
        tops.push(Path::new("/run/media").join(u));
    }
    tops.extend(home.map(Path::to_path_buf));
    let mut out = Vec::new();
    for t in &tops {
        for d in list(t) {
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    for t in tops {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Folders worth trying for one root: for a share, folders named like the share (any case) first;
/// for `X:\Users\name\...`, the home folder for `X:\Users\name`; then every base.
fn candidates(w: &WinPath, bases: &[PathBuf], home: Option<&Path>) -> Vec<(PathBuf, usize)> {
    let mut out: Vec<(PathBuf, usize)> = Vec::new();
    if let Some(share) = &w.share {
        out.extend(bases.iter().filter(|b| b.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(share))).map(|b| (b.clone(), 0)));
    }
    if w.share.is_none()
        && w.rest.len() > 2
        && w.rest[0].eq_ignore_ascii_case("users")
        && let Some(h) = home
    {
        out.push((h.to_path_buf(), 2));
    }
    out.extend(bases.iter().map(|b| (b.clone(), 0)));
    out
}

/// The folder (and the number of leading folders of the rest it stands for) that finds the most of
/// `samples` for their root; none when no candidate finds a single one.
pub fn guess_root(samples: &[WinPath], bases: &[PathBuf], home: Option<&Path>, exists: &dyn Fn(&Path) -> bool) -> Option<(PathBuf, usize, usize)> {
    let first = samples.first()?;
    let mut best: Option<(PathBuf, usize, usize)> = None;
    let tried = samples.len().min(GUESS_SAMPLES);
    for (folder, skip) in candidates(first, bases, home) {
        let hits =
            samples.iter().take(GUESS_SAMPLES).filter(|w| w.rest.len() > skip && exists(&w.rest[skip..].iter().fold(folder.clone(), |p, s| p.join(s)))).count();
        if hits > best.as_ref().map_or(0, |b| b.2) {
            best = Some((folder, skip, hits));
        }
        // the likeliest folders come first: one that finds most of the sample ends the search
        if hits * 2 > tried {
            break;
        }
    }
    best
}

/// A root mapped onto a folder: the folder, and how many leading folders of the rest it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub folder: PathBuf,
    pub skip: usize,
    pub picked: bool,
}

impl Mapping {
    pub fn apply(&self, w: &WinPath) -> Option<PathBuf> {
        (w.rest.len() > self.skip).then(|| w.rest[self.skip..].iter().fold(self.folder.clone(), |p, s| p.join(s)))
    }
}

/// What the rules need to know about the project and this machine.
pub struct Rules<'a> {
    /// Root key → the folder the user picked for this project.
    pub picked: &'a BTreeMap<String, String>,
    pub home: Option<&'a Path>,
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// Folders under which roots are guessed ([`guess_bases`]).
    pub bases: Vec<PathBuf>,
    /// The project's folder, searched by file name (lazily, once).
    pub beside: Option<PathBuf>,
}

/// Run the rules over every saved path. `paths` holds, per media path in the imported film, the
/// path the project saved (its `saved_media` spelling when it has one) and its project-relative
/// fallback. Returns the answer per film path and the root mappings used, guessed ones included.
pub fn find_all(paths: &[(String, String, Option<String>)], rules: &Rules<'_>) -> (BTreeMap<String, Found>, BTreeMap<String, (String, Mapping)>) {
    let exists = rules.exists;
    let mut out = BTreeMap::new();
    let mut later: Vec<(String, WinPath)> = Vec::new();
    for (film_path, saved, relative) in paths {
        if Path::new(film_path).is_absolute() && exists(Path::new(film_path)) {
            out.insert(film_path.clone(), Found::At { file: film_path.clone(), how: How::AsSaved });
        } else if let Some(r) = relative.as_ref().filter(|r| exists(Path::new(r))) {
            out.insert(film_path.clone(), Found::At { file: r.clone(), how: How::ProjectRelative });
        } else if let Some(w) = parse_windows(saved).or_else(|| parse_windows(film_path)) {
            later.push((film_path.clone(), w));
        } else {
            out.insert(film_path.clone(), Found::Missing { why: "not found".into() });
        }
    }
    // roots: the picked folder, else the best guess over a sample of that root's paths
    let mut by_root: BTreeMap<String, Vec<WinPath>> = BTreeMap::new();
    for (_, w) in &later {
        by_root.entry(w.key()).or_default().push(w.clone());
    }
    let mut maps: BTreeMap<String, (String, Mapping)> = BTreeMap::new();
    for (key, ws) in &by_root {
        let shown = ws[0].root.clone();
        if let Some(folder) = rules.picked.get(key) {
            maps.insert(key.clone(), (shown, Mapping { folder: PathBuf::from(folder), skip: 0, picked: true }));
        } else if let Some((folder, skip, _)) = guess_root(ws, &rules.bases, rules.home, exists) {
            maps.insert(key.clone(), (shown, Mapping { folder, skip, picked: false }));
        }
    }
    let mut beside: Option<HashMap<String, Vec<(String, u64)>>> = None;
    let names: std::collections::HashSet<String> = later.iter().map(|(_, w)| w.file_name().to_lowercase()).collect();
    for (film_path, w) in later {
        let mapped = maps.get(&w.key()).and_then(|(root, m)| m.apply(&w).filter(|p| exists(p)).map(|p| (root, m, p)));
        let found = match mapped {
            Some((root, m, p)) => {
                let folder = m.folder.to_string_lossy().into_owned();
                let how = if m.picked { How::Picked { root: root.clone(), folder } } else { How::Guessed { root: root.clone(), folder } };
                Found::At { file: p.to_string_lossy().into_owned(), how }
            }
            None => match &rules.beside {
                Some(dir) => {
                    let idx = beside.get_or_insert_with(|| index(dir, BESIDE_LIMIT, &names));
                    match by_name(idx, w.file_name()) {
                        Ok(file) => Found::At { file, how: How::BesideProject },
                        Err(why) => Found::Missing { why },
                    }
                }
                None => Found::Missing { why: "not found".into() },
            },
        };
        out.insert(film_path, found);
    }
    (out, maps)
}

/// The folders picked for each project, as kept in the data folder: `{project: {root key: folder}}`.
pub fn read_memory(data_dir: Option<&Path>) -> BTreeMap<String, BTreeMap<String, String>> {
    data_dir.and_then(|d| crate::hyprcut_settings::read(d, MEMORY_FILE).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Remember `folder` for `root` in `project`.
pub fn remember(data_dir: &Path, project: &str, root: &str, folder: &str) -> std::io::Result<()> {
    let mut all = read_memory(Some(data_dir));
    all.entry(project.to_string()).or_default().insert(root.to_lowercase(), folder.to_string());
    let text = serde_json::to_vec_pretty(&all).map_err(std::io::Error::other)?;
    crate::hyprcut_settings::write(&data_dir.join(MEMORY_FILE), &text)
}

/// The mappings of a result, as JSON for the command answer and the panel.
pub fn mappings_json(maps: &BTreeMap<String, (String, Mapping)>, found: &BTreeMap<String, Found>) -> Value {
    Value::Array(
        maps.iter()
            .map(|(key, (root, m))| {
                let folder = m.folder.to_string_lossy().into_owned();
                let files = found
                    .values()
                    .filter(|f| matches!(f, Found::At { how: How::Picked { root: r, .. } | How::Guessed { root: r, .. }, .. } if r.to_lowercase() == *key))
                    .count();
                json!({"root": root, "folder": folder, "picked": m.picked, "files": files})
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn windows_paths_split_into_root_and_rest_in_every_spelling() {
        let share = parse_windows(r"\\Box\Footage\jobs\a.mp4").unwrap();
        assert_eq!((share.root.as_str(), share.share.as_deref(), share.rest.join("/")), (r"\\Box\Footage", Some("Footage"), "jobs/a.mp4".into()));
        for other in [r"\\?\UNC\Box\Footage\jobs\a.mp4", "//Box/Footage/jobs/a.mp4", "/UNC/Box/Footage/jobs/a.mp4"] {
            assert_eq!(parse_windows(other).map(|w| (w.key(), w.rest)), Some((share.key(), share.rest.clone())), "{other}");
        }
        let drive = parse_windows(r"w:\Jobs\b.mov").unwrap();
        assert_eq!((drive.root.as_str(), drive.rest.len()), ("W:", 2));
        for not in ["/mnt/x/a.mp4", "clip.mp4", r"\\host", "C:"] {
            assert_eq!(parse_windows(not), None, "{not}");
        }
    }

    /// A pretend drive: these files exist, every folder above them too.
    fn drive(files: &[&str]) -> (HashSet<PathBuf>, impl Fn(&Path) -> bool) {
        let set: HashSet<PathBuf> = files.iter().map(PathBuf::from).collect();
        let s2 = set.clone();
        (set, move |p: &Path| s2.contains(p))
    }

    fn row(p: &str) -> (String, String, Option<String>) {
        (p.to_string(), p.to_string(), None)
    }

    #[test]
    fn a_share_is_guessed_as_the_folder_of_its_name_and_the_guess_is_reported() {
        let (_, exists) = drive(&["/mnt/footage/jobs/a.mp4", "/mnt/footage/jobs/b.mp4"]);
        let picked = BTreeMap::new();
        let bases = vec![PathBuf::from("/mnt/other"), PathBuf::from("/mnt/footage")];
        let rules = Rules { picked: &picked, home: None, exists: &exists, bases, beside: None };
        let (found, maps) = find_all(&[row(r"\\box\Footage\jobs\a.mp4"), row(r"\\box\Footage\jobs\gone.mp4")], &rules);
        assert!(matches!(&found[r"\\box\Footage\jobs\a.mp4"], Found::At { how: How::Guessed { .. }, file } if file == "/mnt/footage/jobs/a.mp4"));
        assert!(matches!(found[r"\\box\Footage\jobs\gone.mp4"], Found::Missing { .. }), "a guess never invents a file");
        assert!(maps.values().all(|(_, m)| !m.picked));
    }

    #[test]
    fn a_picked_folder_wins_over_a_guess_and_users_name_is_the_home_folder() {
        let (_, exists) = drive(&["/mnt/footage/jobs/a.mp4", "/mnt/copy/jobs/a.mp4", "/home/me/Desktop/take.wav"]);
        let mut picked = BTreeMap::new();
        picked.insert(r"\\box\footage".to_string(), "/mnt/copy".to_string());
        let home = PathBuf::from("/home/me");
        let rules = Rules { picked: &picked, home: Some(&home), exists: &exists, bases: vec![PathBuf::from("/mnt/footage")], beside: None };
        let (found, _) = find_all(&[row(r"\\BOX\footage\jobs\a.mp4"), row(r"C:\Users\jespe\Desktop\take.wav")], &rules);
        assert!(matches!(&found[r"\\BOX\footage\jobs\a.mp4"], Found::At { how: How::Picked { .. }, file } if file == "/mnt/copy/jobs/a.mp4"));
        assert!(matches!(&found[r"C:\Users\jespe\Desktop\take.wav"], Found::At { file, .. } if file == "/home/me/Desktop/take.wav"));
    }

    /// By name, only one file links. Several of one name are refused even at one size (two camera
    /// cards' C0001.MP4 of the same length can be byte for byte the same size), and the refusal
    /// lists them, so the right folder can be searched instead.
    #[test]
    fn by_name_links_only_a_name_that_is_one_file() {
        let mut idx = HashMap::new();
        idx.insert("one.wav".to_string(), vec![("/x/one.wav".to_string(), 10), ("/x/one.wav".to_string(), 10)]);
        idx.insert("a.wav".to_string(), vec![("/y/a.wav".to_string(), 10), ("/x/a.wav".to_string(), 10)]);
        idx.insert("b.wav".to_string(), vec![("/x/b.wav".to_string(), 10), ("/y/b.wav".to_string(), 11)]);
        assert_eq!(by_name(&idx, "One.wav"), Ok("/x/one.wav".to_string()), "the same file found twice is one file");
        let why = by_name(&idx, "A.wav").expect_err("two files of one size are refused");
        assert!(why.contains("/x/a.wav") && why.contains("/y/a.wav"), "the refusal lists them: {why}");
        assert!(why.find("/x/a.wav") < why.find("/y/a.wav"), "in path order: {why}");
        let why = by_name(&idx, "b.wav").expect_err("of different sizes too");
        assert!(why.contains("/x/b.wav") && why.contains("/y/b.wav"), "{why}");
        assert!(by_name(&idx, "c.wav").is_err());
    }
}
