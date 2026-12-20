//! Hyprcut: Premiere projects (`.prproj`) in the editor (Jesper Makes fork).
//!
//! Upstream's importer (`craft-prproj` through `filmcraft-interchange`, backported from
//! storytold/filmcraft b8e155e13) reads the project. This module adds what a project saved on
//! another machine needs, and keeps the drive off the UI thread:
//!
//! - [`prepare`] does every drive job: reads the project, finds each media file
//!   ([`crate::hyprcut_relink`]), opens each one found (its container index, as Link Media does)
//!   and reads Scale to Frame Size (`ScaleToFramePolicy`, which `craft-prproj` does not pass on)
//!   and a Motion Scale held at its start keyframe (which it reads wrong): [`clip_facts`].
//!   The app runs it on a worker; the CLI and the control channel run it in place.
//! - [`install`] puts the prepared film into the session with no drive call: one undo step for
//!   the import, one for linking the media.
//! - `hyprcut.premiere.find` links missing media from a folder the user picks (by file name), or
//!   from a folder the user names for a Windows root (`\\host\share`, `X:`), and remembers that
//!   folder for the project. The same split: [`find_prepare`] on a worker, the command applies.
//!
//! Hooks in upstream files: `interchange::import` sends a `.prproj` here; `commands.rs` adds
//! [`commands`]; `media_browser::walk_folder` leaves a folder's projects out of a folder import.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use filmcraft_interchange::{Format, ImportOptions};
use filmcraft_media::{MediaInfo, SharedSource};
use filmcraft_project::{BinId, ItemId, ItemKind, MediaIdentity, MediaRef, Project};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, str_p};
use crate::hyprcut_relink::{self as relink, Found, How, Mapping};
use crate::{EngineError, MediaPool, Result, Services, Session};

/// Files opened side by side while preparing.
const OPEN_THREADS: usize = 8;

// ------------------------------------------------------------------ progress

pub const STAGE_READ: u8 = 0;
pub const STAGE_FIND: u8 = 1;
pub const STAGE_OPEN: u8 = 2;
pub const STAGE_DONE: u8 = 3;

/// How far a worker is, for the card.
#[derive(Default)]
pub struct Progress {
    pub stage: AtomicU8,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
}

impl Progress {
    pub(crate) fn stage(&self, stage: u8, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.stage.store(stage, Ordering::Relaxed);
    }
    /// One line for the card: what the worker is doing and how far, as a fraction when known.
    pub fn text(&self) -> (String, Option<f32>) {
        let (done, total) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        let part = (total > 0).then(|| done.min(total) as f32 / total as f32);
        match self.stage.load(Ordering::Relaxed) {
            STAGE_READ => ("reading the project".into(), None),
            STAGE_FIND => ("finding the footage".into(), None),
            STAGE_OPEN => (format!("opening footage {}/{total}", done.min(total)), part),
            _ => ("putting the film together".into(), Some(1.0)),
        }
    }
}

// ------------------------------------------------------------------ opening found files

/// A media file opened on the worker: what Link Media needs.
#[derive(Clone)]
pub struct Opened {
    pub info: MediaInfo,
    pub identity: Option<MediaIdentity>,
    pub source: SharedSource,
}

/// Open `files` (8 at a time), counting in `progress`.
fn open_all(files: &[String], pool: &MediaPool, services: &dyn Services, progress: &Progress) -> HashMap<String, std::result::Result<Opened, String>> {
    let out = std::sync::Mutex::new(HashMap::new());
    let next = AtomicUsize::new(0);
    let one = |file: &String| {
        let r = pool
            .open_file(file, services)
            .map(|src| Opened { info: src.info().clone(), identity: crate::relink::identity_of(services, file).ok(), source: src })
            .map_err(|e| e.to_string());
        out.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(file.clone(), r);
        progress.done.fetch_add(1, Ordering::Relaxed);
    };
    if cfg!(target_arch = "wasm32") {
        files.iter().for_each(one);
    } else {
        std::thread::scope(|scope| {
            for _ in 0..OPEN_THREADS.min(files.len()) {
                scope.spawn(|| {
                    while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        one(f);
                    }
                });
            }
        });
    }
    out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn exists(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file())
}

fn list_dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.') && e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute())
}

// ------------------------------------------------------------------ what craft-prproj misses

/// What a Premiere video clip says that `craft-prproj` does not pass on (or reads wrong).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipFacts {
    /// Scale to Frame Size: its clip has a `ScaleToFramePolicy` other than 0.
    pub fit: bool,
    /// Motion Scale is time-varying with no keyframes after its start keyframe: Premiere holds
    /// the start keyframe's value all through the clip, while `CurrentValue` (what the importer
    /// reads) is a leftover of the panel. Measured on his sander short: 62 renders as his export,
    /// 97 does not.
    pub held_scale: Option<f64>,
}

/// The facts of each video clip (`VideoClipTrackItem`), by `ObjectID`. Scale to Frame Size is read
/// along VideoClipTrackItem > SubClip > Clip, Motion Scale along VideoClipTrackItem > Components >
/// the `AE.ADBE Motion` component > its parameter 2, as in his own files. None when the XML cannot
/// be read.
pub fn clip_facts(bytes: &[u8]) -> Option<HashMap<String, ClipFacts>> {
    let raw = expand(bytes)?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&raw).ok()?).ok()?;
    let root = doc.root_element();
    let ids: HashMap<&str, roxmltree::Node> = root.children().filter_map(|n| n.attribute("ObjectID").map(|id| (id, n))).collect();
    let refs = |n: roxmltree::Node<'_, '_>, tag: &str| -> Vec<roxmltree::Node<'_, '_>> {
        n.descendants().filter(|d| d.has_tag_name(tag)).filter_map(|d| ids.get(d.attribute("ObjectRef")?).copied()).collect()
    };
    let text =
        |n: roxmltree::Node<'_, '_>, tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim).unwrap_or("").to_string();
    let mut out = HashMap::new();
    for (id, n) in &ids {
        if !n.has_tag_name("VideoClipTrackItem") {
            continue;
        }
        let mut facts = ClipFacts::default();
        if let Some(clip) = refs(*n, "SubClip").first().and_then(|s| refs(*s, "Clip").first().copied()) {
            let policy = text(clip, "ScaleToFramePolicy");
            facts.fit = !policy.is_empty() && policy != "0";
        }
        let motion = refs(*n, "Components").into_iter().flat_map(|c| refs(c, "Component")).find(|c| text(*c, "MatchName") == "AE.ADBE Motion");
        let scale = motion.and_then(|m| refs(m, "Param").into_iter().find(|p| text(*p, "ParameterID") == "2"));
        if let Some(p) = scale
            && text(p, "IsTimeVarying") == "true"
            && text(p, "Keyframes").is_empty()
        {
            facts.held_scale = text(p, "StartKeyframe").split(',').nth(1).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        }
        if facts != ClipFacts::default() {
            out.insert((*id).to_string(), facts);
        }
    }
    Some(out)
}

/// The project's XML: gunzipped when it is compressed (bounded as `craft-prproj` bounds it).
pub(crate) fn expand(bytes: &[u8]) -> Option<std::borrow::Cow<'_, [u8]>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Some(std::borrow::Cow::Borrowed(bytes));
    }
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes).take(craft_prproj::MAX_DOCUMENT_BYTES as u64 + 1).read_to_end(&mut out).ok()?;
    Some(std::borrow::Cow::Owned(out))
}

/// Mark the film's video clips that Premiere scaled to the frame, and give a held Motion Scale its
/// value. Clips are matched by sequence name, start and media file; a key whose clips disagree is
/// left alone and counted. Returns (fitted, scales held, unsure).
fn carry_facts(fragment: &mut Project, doc: &craft_prproj::Document, facts: &HashMap<String, ClipFacts>) -> (usize, usize, usize) {
    let mut keys: HashMap<(String, i64, String), Option<ClipFacts>> = HashMap::new();
    for seq in &doc.sequences {
        for t in seq.tracks.iter().filter(|t| t.kind == "video") {
            for it in &t.items {
                let key = (seq.name.clone(), it.start.0, it.media_path.clone().unwrap_or_default());
                let f = facts.get(&it.object_id).copied().unwrap_or_default();
                keys.entry(key).and_modify(|v| *v = v.filter(|x| *x == f)).or_insert(Some(f));
            }
        }
    }
    let paths: HashMap<ItemId, String> = fragment
        .items
        .iter()
        .filter_map(|(id, i)| match i.as_media().map(|m| &m.media) {
            Some(MediaRef::File { path }) => Some((*id, path.clone())),
            _ => None,
        })
        .collect();
    let (mut fitted, mut held, mut unsure) = (0, 0, 0);
    for item in fragment.items.values_mut() {
        let name = item.name.clone();
        let Some(seq) = item.as_sequence_mut() else { continue };
        for it in seq.video_tracks.iter_mut().flat_map(|t| t.items.iter_mut()) {
            let Some(path) = paths.get(&it.item) else { continue };
            match keys.get(&(name.clone(), it.start.0, path.clone())) {
                Some(Some(f)) => {
                    if f.fit {
                        it.scale_to_frame = true;
                        fitted += 1;
                    }
                    if let Some(v) = f.held_scale
                        && let Some(p) = it.effect_mut("motion").and_then(|m| m.params.get_mut("scale"))
                        && p.keyframes.is_empty()
                    {
                        p.value = filmcraft_project::ParamValue::Float(v);
                        held += 1;
                    }
                }
                Some(None) => unsure += 1,
                None => {}
            }
        }
    }
    (fitted, held, unsure)
}

// ------------------------------------------------------------------ prepare and install

/// A Premiere project read, its footage found and opened, ready for [`install`].
pub struct Prepared {
    pub path: String,
    /// The format's name, for the answer.
    format: &'static str,
    fragment: filmcraft_interchange::Imported,
    report: Vec<String>,
    not_carried: Vec<String>,
    /// Film path (as the importer wrote it) → where it was found, or why not.
    found: BTreeMap<String, Found>,
    maps: BTreeMap<String, (String, Mapping)>,
    opened: HashMap<String, std::result::Result<Opened, String>>,
    /// (clips scaled to the frame, Motion Scales held at their start value, clips left alone).
    fitted: (usize, usize, usize),
    /// Film path → the path the project saved for it (its Windows spelling), for the missing list.
    saved: HashMap<String, String>,
}

fn report_lines(r: &filmcraft_interchange::Report) -> Vec<String> {
    r.entries.iter().map(|e| if e.count > 1 { format!("{} (×{})", e.message, e.count) } else { e.message.clone() }).collect()
}

/// Every drive job of a Premiere import. Runs on a worker in the app.
pub fn prepare(services: &dyn Services, pool: &MediaPool, data_dir: Option<&Path>, path: &str, progress: &Progress) -> std::result::Result<Prepared, String> {
    progress.stage(STAGE_READ, 0);
    let document = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let bytes = services.read_file_bounded(path, craft_prproj::MAX_DOCUMENT_BYTES as u64).map_err(|e| format!("{path}: {e}"))?;
    let base = document.parent().map(|d| d.to_string_lossy().into_owned());
    let opts = ImportOptions { base_dir: base.clone(), name: document.file_stem().map(|n| n.to_string_lossy().into_owned()), ..Default::default() };
    let (mut fragment, report) = filmcraft_interchange::import_with(&bytes, Format::Prproj, &opts).map_err(|e| format!("{path}: {e}"))?;
    let mut doc_report = craft_prproj::Report::default();
    let doc = craft_prproj::read(&bytes, base.as_deref(), &mut doc_report).map_err(|e| format!("{path}: {e}"))?;
    let mut not_carried = filmcraft_interchange::hyprcut_interchange::not_carried(&report);
    let mut report = report_lines(&report);
    crate::hyprcut_premiere_titles::carry_into(&bytes, &mut fragment.project, &doc, &mut not_carried);
    not_carried.extend(transition_lines(&doc));
    let fitted = match clip_facts(&bytes) {
        Some(facts) => carry_facts(&mut fragment.project, &doc, &facts),
        None => {
            report.push("Scale to Frame Size could not be read: clips play at their own size.".into());
            (0, 0, 0)
        }
    };
    let read = ReadDoc { format: Format::Prproj.name(), fragment, report, not_carried, fitted };
    find_and_open(
        services,
        pool,
        data_dir,
        &document,
        read,
        |p| (doc.saved_media.get(p).cloned().unwrap_or_else(|| p.to_string()), doc.relative_media.get(p).cloned()),
        progress,
    )
}

/// The transitions Tokigami has no match for, one line per kind with its count. A transition two
/// clips share is counted once.
fn transition_lines(doc: &craft_prproj::Document) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut lines: BTreeMap<String, usize> = BTreeMap::new();
    for t in doc.sequences.iter().flat_map(|q| &q.tracks) {
        for tr in t.items.iter().flat_map(|i| &i.transitions) {
            if !tr.object_id.is_empty() && !seen.insert(tr.object_id.clone()) {
                continue;
            }
            if let Some(why) = filmcraft_interchange::hyprcut_interchange::unsupported_transition(&tr.name, t.kind == "audio") {
                *lines.entry(why).or_default() += 1;
            }
        }
    }
    lines.into_iter().map(|(why, n)| if n > 1 { format!("{why} ({n} times)") } else { why }).collect()
}

/// A document read by any importer, before its footage is found.
pub struct ReadDoc {
    pub format: &'static str,
    pub fragment: filmcraft_interchange::Imported,
    pub report: Vec<String>,
    /// The report's warnings: what did not come across.
    pub not_carried: Vec<String>,
    pub fitted: (usize, usize, usize),
}

/// Find and open the footage of a document another editor wrote (any format): the drive jobs of
/// [`prepare`] after the reading. Runs on a worker in the app (`hyprcut_interchange`).
pub fn prepare_read(
    services: &dyn Services,
    pool: &MediaPool,
    data_dir: Option<&Path>,
    path: &str,
    read: ReadDoc,
    progress: &Progress,
) -> std::result::Result<Prepared, String> {
    let document = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    find_and_open(services, pool, data_dir, &document, read, |p| (p.to_string(), None), progress)
}

fn find_and_open(
    services: &dyn Services,
    pool: &MediaPool,
    data_dir: Option<&Path>,
    document: &Path,
    read: ReadDoc,
    saved_of: impl Fn(&str) -> (String, Option<String>),
    progress: &Progress,
) -> std::result::Result<Prepared, String> {
    let ReadDoc { format, fragment, report, not_carried, fitted } = read;
    // what the rules need: per film path, the spelling the project saved and its relative fallback
    progress.stage(STAGE_FIND, 0);
    let mut rows: Vec<(String, String, Option<String>)> = fragment
        .project
        .items
        .values()
        .filter_map(|i| i.as_media())
        .flat_map(|m| [Some(&m.media), m.proxy.as_ref()])
        .filter_map(|r| match r {
            Some(MediaRef::File { path }) => Some(path.clone()),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|p| {
            let (saved, relative) = saved_of(&p);
            (p, saved, relative)
        })
        .collect();
    rows.sort();
    let memory = relink::read_memory(data_dir);
    let picked = memory.get(&document.to_string_lossy().into_owned()).cloned().unwrap_or_default();
    let home = home();
    let rules = relink::Rules {
        picked: &picked,
        home: home.as_deref(),
        exists: &exists,
        bases: relink::guess_bases(home.as_deref(), &list_dirs),
        beside: document.parent().map(Path::to_path_buf),
    };
    let (found, maps) = relink::find_all(&rows, &rules);
    let saved: HashMap<String, String> = rows.iter().map(|(p, s, _)| (p.clone(), s.clone())).collect();
    let files: Vec<String> = found
        .values()
        .filter_map(|f| match f {
            Found::At { file, .. } => Some(file.clone()),
            Found::Missing { .. } => None,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    progress.stage(STAGE_OPEN, files.len());
    let opened = open_all(&files, pool, services, progress);
    progress.stage(STAGE_DONE, 0);
    Ok(Prepared { path: document.to_string_lossy().into_owned(), format, fragment, report, not_carried, found, maps, opened, fitted, saved })
}

/// Set each new media item's file to `file`, and link what was opened, as one undo step. Returns
/// (linked, failed to open: (item, file, why)).
fn link(
    s: &mut Session,
    links: &[(ItemId, String)],
    opened: &HashMap<String, std::result::Result<Opened, String>>,
    label: &str,
) -> Result<(usize, Vec<(ItemId, String, String)>)> {
    let mut ok: Vec<(ItemId, String, Opened)> = Vec::new();
    let mut bad = Vec::new();
    for (id, file) in links {
        match opened.get(file) {
            Some(Ok(o)) => ok.push((*id, file.clone(), o.clone())),
            Some(Err(e)) => bad.push((*id, file.clone(), e.clone())),
            None => bad.push((*id, file.clone(), "not opened".into())),
        }
    }
    if ok.is_empty() {
        return Ok((0, bad));
    }
    let ids: HashSet<ItemId> = ok.iter().map(|o| o.0).collect();
    s.edit(label, |proj, _| {
        for (id, file, o) in &ok {
            if let Some(m) = proj.items.get_mut(id).and_then(|i| i.as_media_mut()) {
                m.media = MediaRef::File { path: file.clone() };
                m.info = o.info.clone();
                m.offline = false;
                m.identity = o.identity;
            }
        }
        // the picture sizes are now the files' own: centre their clips' anchors
        let seqs: Vec<ItemId> = proj.sequences().map(|i| i.id).collect();
        let seqs: HashSet<ItemId> = seqs.into_iter().collect();
        proj.resolve_placed_auto_points(|q| seqs.contains(&q), |source| ids.contains(&source.id));
        Ok(())
    })?;
    for (id, file, o) in &ok {
        s.media.insert_file(*id, file, o.source.clone());
    }
    Ok((ok.len(), bad))
}

/// Put a prepared film into the session: no drive call. `replace` starts a new film first (File >
/// Open); otherwise the film's sequences and media land in `bin` (File > Import).
pub fn install(s: &mut Session, prepared: Prepared, bin: Option<BinId>, replace: bool) -> Result<Value> {
    let Prepared { path, format, mut fragment, report, not_carried, found, maps, opened, fitted, saved } = prepared;
    let name = Path::new(&path).file_stem().map_or_else(|| "Premiere project".into(), |n| n.to_string_lossy().into_owned());
    // RE-17 (A50): checked before anything is replaced, so a project that cannot go in leaves the open film as it was
    for item in fragment.project.items.values() {
        if let ItemKind::Sequence(q) = &item.kind {
            q.settings.validate().map_err(|e| EngineError::Other(format!("{path}: invalid imported sequence settings: {e}")))?;
        }
    }
    if replace {
        s.execute("file.newProject", json!({ "name": name }))?;
    }
    // the found files go in now; what is missing keeps the path the project saved
    fragment.project.saved_media_paths.clear();
    let mut links_by_path: HashMap<String, String> = HashMap::new();
    for (film_path, f) in &found {
        if let Found::At { file, .. } = f {
            links_by_path.insert(film_path.clone(), file.clone());
        }
    }
    let before: HashSet<ItemId> = s.project.items.keys().copied().collect();
    let seqs = s.edit(&format!("Import {name}"), |proj, _| {
        let seqs = filmcraft_interchange::merge_into(proj, fragment, bin);
        proj.resolve_placed_auto_points(
            |q| !before.contains(&q),
            |source| !matches!(&source.kind, ItemKind::Media(m) if matches!(m.media, MediaRef::File { .. })),
        );
        Ok(seqs)
    })?;
    let mut links = Vec::new();
    let mut missing = Vec::new();
    for item in s.project.items.values().filter(|i| !before.contains(&i.id)) {
        let Some(MediaRef::File { path: p }) = item.as_media().map(|m| &m.media) else { continue };
        match links_by_path.get(p) {
            Some(file) => links.push((item.id, file.clone())),
            None => {
                let why = match found.get(p) {
                    Some(Found::Missing { why }) => why.clone(),
                    _ => "not found".into(),
                };
                let shown = saved.get(p).unwrap_or(p);
                missing.push(json!({"item": item.id.0, "name": item.name, "saved": shown, "why": why}));
            }
        }
    }
    s.media.add_stored_paths(links.iter().map(|l| l.1.clone()), Some(&path));
    let (linked, failed) = link(s, &links, &opened, "Link Media")?;
    for (id, file, why) in failed {
        let name = s.project.item(id).map(|i| i.name.clone()).unwrap_or_default();
        missing.push(json!({"item": id.0, "name": name, "saved": file, "why": format!("found, but did not open: {why}")}));
    }
    if let Some(&first) = seqs.first() {
        s.state.active_sequence = Some(first);
        if !s.state.open_sequences.contains(&first) {
            s.state.open_sequences.push(first);
        }
    }
    let mut how: BTreeMap<String, usize> = BTreeMap::new();
    for f in found.values() {
        if let Found::At { how: h, .. } = f {
            let key = match h {
                How::AsSaved => "as saved",
                How::ProjectRelative => "project-relative",
                How::Picked { .. } => "picked folder",
                How::Guessed { .. } => "guessed folder",
                How::BesideProject => "by name beside the project",
                How::Searched { .. } => "by name in a searched folder",
            };
            *how.entry(key.into()).or_default() += 1;
        }
    }
    Ok(json!({
        "format": format,
        "project": path,
        "sequences": seqs.iter().map(|i| i.0).collect::<Vec<_>>(),
        "linkedMedia": linked,
        "missing": missing,
        "offlineMedia": missing.iter().filter_map(|m| m["saved"].as_str()).collect::<Vec<_>>(),
        "folders": relink::mappings_json(&maps, &found),
        "found": how,
        "scaleToFrame": {"clips": fitted.0, "unsure": fitted.2},
        "heldScale": fitted.1,
        "report": report,
        "notCarried": not_carried,
    }))
}

// ------------------------------------------------------------------ staging (worker → UI thread)

enum Staged {
    Import(Box<Prepared>),
    Find(Finding),
}

thread_local! {
    static STAGED: RefCell<Option<Staged>> = const { RefCell::new(None) };
}

/// Run `f` (the command, on the UI thread) with a worker's import ready for it.
pub fn replay_import<R>(prepared: Prepared, f: impl FnOnce() -> R) -> R {
    STAGED.with(|s| *s.borrow_mut() = Some(Staged::Import(Box::new(prepared))));
    let r = f();
    STAGED.with(|s| *s.borrow_mut() = None);
    r
}

/// Run `f` with a worker's folder search ready for it.
pub fn replay_find<R>(finding: Finding, f: impl FnOnce() -> R) -> R {
    STAGED.with(|s| *s.borrow_mut() = Some(Staged::Find(finding)));
    let r = f();
    STAGED.with(|s| *s.borrow_mut() = None);
    r
}

pub(crate) fn take_import(path: &str) -> Option<Prepared> {
    STAGED.with(|s| {
        let mut slot = s.borrow_mut();
        let abs = std::path::absolute(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string());
        match slot.take() {
            Some(Staged::Import(p)) if p.path == abs => Some(*p),
            other => {
                *slot = other;
                None
            }
        }
    })
}

fn take_find(key: &str) -> Option<Finding> {
    STAGED.with(|s| {
        let mut slot = s.borrow_mut();
        match slot.take() {
            Some(Staged::Find(f)) if f.key == key => Some(f),
            other => {
                *slot = other;
                None
            }
        }
    })
}

pub(crate) fn data_dir(s: &Session) -> Option<PathBuf> {
    s.persistence.as_ref().map(|p| p.data_dir.clone())
}

/// `interchange::import` hook: `file.import` of a `.prproj`. With a worker's import staged it
/// only installs; otherwise (CLI, control channel) it prepares in place first.
pub fn import(s: &mut Session, path: &str, bin: Option<BinId>, replace: bool) -> Result<Value> {
    let prepared = match take_import(path) {
        Some(p) => p,
        None => prepare(&*s.services.clone(), &s.media.clone(), data_dir(s).as_deref(), path, &Progress::default()).map_err(EngineError::Other)?,
    };
    install(s, prepared, bin, replace)
}

// ------------------------------------------------------------------ finding missing media

/// What a search found for the film's missing media, ready for the command to link.
pub struct Finding {
    key: String,
    links: Vec<(ItemId, String, How)>,
    still: Vec<(ItemId, String, String)>,
    /// Root key → (shown root, folder) learnt from what was found, to remember for the project.
    learnt: BTreeMap<String, (String, String)>,
    opened: HashMap<String, std::result::Result<Opened, String>>,
}

/// The key that ties a staged search to the command that applies it.
pub fn find_key(p: &Value) -> String {
    format!("{}|{}", str_p(p, "folder").unwrap_or(""), str_p(p, "root").unwrap_or(""))
}

/// The film's file media whose file is not there (asked on this thread: a worker in the app).
pub fn missing_files(project: &Project, only: Option<&HashSet<ItemId>>) -> Vec<(ItemId, String)> {
    project
        .items
        .values()
        .filter(|i| only.is_none_or(|o| o.contains(&i.id)))
        .filter_map(|i| match i.as_media().map(|m| &m.media) {
            Some(MediaRef::File { path }) if !exists(Path::new(path)) => Some((i.id, path.clone())),
            _ => None,
        })
        .collect()
}

/// The folder a root stands for, from one file found for it: `found` minus the saved rest.
fn learn(w: &relink::WinPath, found: &str) -> Option<String> {
    let mut p = PathBuf::from(found);
    for seg in w.rest.iter().rev() {
        if !p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(seg)) {
            return None;
        }
        p.pop();
    }
    Some(p.to_string_lossy().into_owned())
}

/// Every drive job of `hyprcut.premiere.find`: with `root`, map that Windows root onto `folder`;
/// without, look for each missing file by name under `folder`. Then open what was found.
pub fn find_prepare(project: &Project, pool: &MediaPool, services: &dyn Services, p: &Value, progress: &Progress) -> std::result::Result<Finding, String> {
    let folder = str_p(p, "folder").ok_or("need `folder`")?.to_string();
    let root = str_p(p, "root").map(str::to_lowercase);
    let only: Option<HashSet<ItemId>> = p.get("items").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(ItemId).collect());
    progress.stage(STAGE_FIND, 0);
    let missing = missing_files(project, only.as_ref());
    let mut links = Vec::new();
    let mut still = Vec::new();
    let mut learnt = BTreeMap::new();
    let names: HashSet<String> = missing.iter().map(|(_, saved)| relink::file_name_of(saved).to_lowercase()).collect();
    let index = if root.is_none() { relink::index(Path::new(&folder), relink::SEARCH_LIMIT, &names) } else { HashMap::new() };
    for (id, saved) in missing {
        let w = relink::parse_windows(&saved);
        let hit = match (&root, &w) {
            (Some(r), Some(w)) if w.key() == *r => {
                let f = w.under(Path::new(&folder));
                if exists(&f) { Ok(f.to_string_lossy().into_owned()) } else { Err(format!("not under {folder}")) }
            }
            (Some(_), _) => continue,
            (None, _) => relink::by_name(&index, relink::file_name_of(&saved)),
        };
        match hit {
            Ok(file) => {
                if let Some(w) = &w
                    && let Some(f) = learn(w, &file)
                {
                    learnt.entry(w.key()).or_insert((w.root.clone(), f));
                }
                let how = match &root {
                    Some(_) => How::Picked { root: w.as_ref().map(|w| w.root.clone()).unwrap_or_default(), folder: folder.clone() },
                    None => How::Searched { folder: folder.clone() },
                };
                links.push((id, file, how));
            }
            Err(why) => still.push((id, saved, why)),
        }
    }
    let files: Vec<String> = links.iter().map(|l| l.1.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    progress.stage(STAGE_OPEN, files.len());
    let opened = open_all(&files, pool, services, progress);
    progress.stage(STAGE_DONE, 0);
    Ok(Finding { key: find_key(p), links, still, learnt, opened })
}

/// `hyprcut.premiere.find {folder, root?, items?, project?}`.
fn find(s: &mut Session, p: &Value) -> Result<Value> {
    let finding = match take_find(&find_key(p)) {
        Some(f) => f,
        None => {
            let (project, pool, services) = (s.project.clone(), s.media.clone(), s.services.clone());
            find_prepare(&project, &pool, &*services, p, &Progress::default()).map_err(|e| bad("hyprcut.premiere.find", e))?
        }
    };
    let Finding { links, mut still, learnt, opened, .. } = finding;
    let pairs: Vec<(ItemId, String)> = links.iter().map(|l| (l.0, l.1.clone())).collect();
    let (linked, failed) = link(s, &pairs, &opened, "Find Media")?;
    still.extend(failed.into_iter().map(|(id, f, why)| (id, f, format!("found, but did not open: {why}"))));
    let mut remembered = Vec::new();
    if let (Some(project), Some(dir)) = (str_p(p, "project"), data_dir(s)) {
        for (root, folder) in learnt.values() {
            if relink::remember(&dir, project, root, folder).is_ok() {
                remembered.push(json!({"root": root, "folder": folder}));
            }
        }
    }
    let name = |id: ItemId| s.project.item(id).map(|i| i.name.clone()).unwrap_or_default();
    Ok(json!({
        "linked": linked,
        "found": links.iter().map(|(id, f, how)| json!({"item": id.0, "file": f, "how": how.text()})).collect::<Vec<_>>(),
        "missing": still.iter().map(|(id, saved, why)| json!({"item": id.0, "name": name(*id), "saved": saved, "why": why})).collect::<Vec<_>>(),
        "remembered": remembered,
    }))
}

/// `hyprcut.premiere.import {path, bin?, replace?}`: what the app runs once its worker is done.
fn import_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad("hyprcut.premiere.import", "need `path`"))?.to_string();
    let bin = p.get("bin").and_then(Value::as_u64).map(BinId);
    let replace = p.get("replace").and_then(Value::as_bool).unwrap_or(false);
    import(s, &path, bin, replace)
}

/// `hyprcut.premiere.folders {project}`: the folders picked for a project's Windows roots.
fn folders(s: &mut Session, p: &Value) -> Result<Value> {
    let project = str_p(p, "project").ok_or_else(|| bad("hyprcut.premiere.folders", "need `project`"))?;
    let all = relink::read_memory(data_dir(s).as_deref());
    Ok(json!({"project": project, "folders": all.get(project).cloned().unwrap_or_default()}))
}

/// `hyprcut.premiere.setFolder {project, root, folder}`: remember a folder for a root.
fn set_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let get = |k: &str| str_p(p, k).ok_or_else(|| bad("hyprcut.premiere.setFolder", format!("need `{k}`")));
    let (project, root, folder) = (get("project")?, get("root")?, get("folder")?);
    let dir = data_dir(s).ok_or_else(|| bad("hyprcut.premiere.setFolder", "no data folder in this session"))?;
    relink::remember(&dir, project, root, folder).map_err(|e| EngineError::Other(e.to_string()))?;
    Ok(json!({"project": project, "root": root, "folder": folder}))
}

fn spec(id: &'static str, label: &'static str, params: &'static str, journal: bool, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec("hyprcut.premiere.import", "Import Premiere Project", r#"{"path":str,"bin":binId?,"replace":bool?}"#, true, import_cmd),
        spec("hyprcut.premiere.find", "Find Missing Media", r#"{"folder":str,"root":str?,"items":[itemId]?,"project":str?}"#, true, find),
        spec("hyprcut.premiere.folders", "Premiere Folders", r#"{"project":str}"#, false, folders),
        spec("hyprcut.premiere.setFolder", "Remember Premiere Folder", r#"{"project":str,"root":str,"folder":str}"#, false, set_folder),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RE-17 (A50): a Premiere project that cannot go in is refused before the open film is
    /// replaced: the film, its edits and their undo stay.
    #[test]
    fn a_premiere_open_that_cannot_go_in_leaves_the_open_film() {
        let dir = std::env::temp_dir().join(format!("tk-premiere-a50-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        // a saved film: a new one could replace it (its unsaved edit goes to an auto-save version)
        s.execute("file.saveAs", json!({"path": dir.join("film.tokigami").to_string_lossy()})).unwrap();
        s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        let (epoch, project) = (s.document_epoch, s.project.clone());
        let mut fragment = Project::new("broken");
        let settings = filmcraft_project::SequenceSettings { width: 0, ..Default::default() };
        fragment.new_sequence("Bad", settings, 1, 1, None);
        let prepared = Prepared {
            path: "/nowhere/cut.prproj".into(),
            format: "Premiere Pro",
            fragment: filmcraft_interchange::Imported { project: fragment, sequences: Vec::new() },
            report: Vec::new(),
            not_carried: Vec::new(),
            found: BTreeMap::new(),
            maps: BTreeMap::new(),
            opened: HashMap::new(),
            fitted: (0, 0, 0),
            saved: HashMap::new(),
        };
        assert!(install(&mut s, prepared, None, true).is_err());
        assert_eq!(s.document_epoch, epoch, "no new film was started");
        assert_eq!(*s.project, *project);
        assert!(s.is_dirty() && s.is_enabled("edit.undo"), "the edit and its undo are still there");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// craft-prproj drops its own "transition not supported" line, so a transition Tokigami lacks
    /// became a Cross Dissolve with nothing said; a transition two clips share is one transition.
    #[test]
    fn a_transition_tokigami_lacks_is_on_the_not_carried_list_once() {
        let tr = |head: bool, name: &str, id: &str| json!({"object_id": id, "head": head, "name": name, "duration": 1});
        let item = |id: &str, trs: Value| {
            json!({"object_id": id, "label": id, "start": 0, "end": 1, "source_in": 0, "source_out": 1, "speed": 1.0,
                "media_path": null, "nested_sequence": null, "text": null, "audio_category": null, "effects": [], "motion": {}, "transitions": trs})
        };
        let doc: craft_prproj::Document =
            serde_json::from_value(json!({"sequences": [{"object_uid": "u", "name": "S", "width": 1080, "height": 1920, "work_out": 0,
            "tracks": [{"kind": "video", "index": 0, "muted": false, "items": [
                item("a", json!([tr(false, "Light Sweep Zoom", "t1")])),
                item("b", json!([tr(true, "Light Sweep Zoom", "t1"), tr(false, "Cross Dissolve", "t2")])),
            ]}]}]}))
            .unwrap();
        let lines = transition_lines(&doc);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("Light Sweep Zoom") && !lines[0].contains("times"), "{lines:?}");
    }

    #[test]
    fn the_root_folder_is_learnt_from_a_found_file_only_when_the_rest_matches() {
        let w = relink::parse_windows(r"\\box\Footage\jobs\A.mp4").unwrap();
        assert_eq!(learn(&w, "/mnt/foot/jobs/a.mp4").as_deref(), Some("/mnt/foot"));
        assert_eq!(learn(&w, "/mnt/foot/other/a.mp4"), None);
    }

    #[test]
    fn scale_to_frame_and_a_held_scale_are_read_along_the_clip_chain() {
        let xml = r#"<PremiereData>
<VideoClipTrackItem ObjectID="1"><ClipTrackItem><SubClip ObjectRef="2"/><ComponentOwner><Components ObjectRef="7"/></ComponentOwner></ClipTrackItem></VideoClipTrackItem>
<SubClip ObjectID="2"><Clip ObjectRef="3"/></SubClip>
<VideoClip ObjectID="3"><ScaleToFramePolicy>2</ScaleToFramePolicy></VideoClip>
<VideoComponentChain ObjectID="7"><ComponentChain><Components><Component Index="0" ObjectRef="8"/></Components></ComponentChain></VideoComponentChain>
<VideoFilterComponent ObjectID="8"><MatchName>AE.ADBE Motion</MatchName><Params><Param Index="0" ObjectRef="9"/></Params></VideoFilterComponent>
<VideoComponentParam ObjectID="9"><ParameterID>2</ParameterID><IsTimeVarying>true</IsTimeVarying><StartKeyframe>-91445760000000000,62.,0,0,0,0,0,0</StartKeyframe><CurrentValue>97</CurrentValue></VideoComponentParam>
<VideoClipTrackItem ObjectID="4"><ClipTrackItem><SubClip ObjectRef="5"/><ComponentOwner><Components ObjectRef="10"/></ComponentOwner></ClipTrackItem></VideoClipTrackItem>
<SubClip ObjectID="5"><Clip ObjectRef="6"/></SubClip>
<VideoClip ObjectID="6"><ScaleToFramePolicy>0</ScaleToFramePolicy></VideoClip>
<VideoComponentChain ObjectID="10"><ComponentChain><Components><Component Index="0" ObjectRef="11"/></Components></ComponentChain></VideoComponentChain>
<VideoFilterComponent ObjectID="11"><MatchName>AE.ADBE Motion</MatchName><Params><Param Index="0" ObjectRef="12"/></Params></VideoFilterComponent>
<VideoComponentParam ObjectID="12"><ParameterID>2</ParameterID><IsTimeVarying>true</IsTimeVarying><StartKeyframe>-91445760000000000,100.,0,0,0,0,0,0</StartKeyframe><Keyframes>1,100.,0,0,0,0,0,0;2,150.,0,0,0,0,0,0;</Keyframes></VideoComponentParam>
</PremiereData>"#;
        let plain = clip_facts(xml.as_bytes()).unwrap();
        let mut gz = Vec::new();
        {
            use std::io::Write;
            let mut e = flate2::write::GzEncoder::new(&mut gz, flate2::Compression::fast());
            e.write_all(xml.as_bytes()).unwrap();
        }
        assert_eq!(clip_facts(&gz), Some(plain.clone()));
        let one = plain.get("1").copied().unwrap_or_default();
        assert!(one.fit, "{plain:?}");
        assert_eq!(one.held_scale, Some(62.0), "the start keyframe holds, not the panel's CurrentValue");
        assert!(!plain.contains_key("4"), "not fitted and keyed: nothing to carry, {plain:?}");
    }
}
