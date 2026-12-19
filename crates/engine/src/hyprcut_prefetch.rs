//! Hyprcut controlled load (Jesper Makes fork): everything `file.open` asks the drive, asked
//! ahead of time on a worker thread.
//!
//! `file.open` runs on the UI thread and, for every media file of the project, asks the drive
//! whether the file is there (twice: [`crate::doc_path::absolutize`] and [`crate::relink::scan`]),
//! besides reading the project file and the header of every still. On a cold network drive each
//! answer takes tens of milliseconds, and a film with 500 files freezes the window for half a
//! minute.
//!
//! [`prefetch`] runs on a worker. It reads the project file, stats the media files on several
//! threads, then runs the very same engine code as the open (`absolutize`, the still migration,
//! the missing-media scan) on a copy, and keeps every answer the drive gave. [`replay`] then runs
//! the real `file.open` on the UI thread with those answers in hand: the hooks in
//! [`crate::FsServices`] and `absolutize` find them and never touch the drive. An answer that is
//! not there (a path the dry run did not ask about) falls back to the drive, so the open is never
//! wrong, only slower.
//!
//! Upstream lines touched for this: `Path::is_file` in `doc_path::absolutize` goes through
//! [`is_file`]; `doc_path::spelled_out` goes through [`spelled`]; `FsServices::{read_file_bounded, file_size, reader}` each start with one replay
//! lookup; `Services::file_stamp` too.
//!
//! SP-02 (improvement spec, `docs/hyprcut/sp02-open-2026-12-19.md`): the prefetch also keeps the
//! film it decoded, and `project_import::read` takes it during the replay instead of decoding the
//! same bytes again on the UI thread. It asks, side by side, what `Session::note_saved_reads`
//! asks at the open (the stamp and spelling of every file a saved read names), which a film saved
//! with read records sent to the drive on the UI thread (958 calls, 20.8 s, on the lamp film).

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use filmcraft_media::{ByteReader, SharedReader, SharedSource};
use filmcraft_project::MediaRef;
use serde_json::Value;

use crate::Services;
use crate::media_browser::DirEntry;

/// A drive answer that can be kept and given again: the value, or the error's kind and text.
type Kept<T> = Result<T, (io::ErrorKind, String)>;

fn keep<T>(r: io::Result<T>) -> Kept<T> {
    r.map_err(|e| (e.kind(), e.to_string()))
}

fn give<T: Clone>(k: &Kept<T>) -> io::Result<T> {
    k.clone().map_err(|(kind, text)| io::Error::new(kind, text))
}

/// What one reader was asked during the dry run: its length and every range read.
struct Reads {
    len: u64,
    ranges: Mutex<HashMap<(u64, usize), Vec<u8>>>,
}

#[derive(Default)]
struct Answers {
    /// The project file: its path and bytes (given once).
    project: Mutex<Option<(String, Kept<Vec<u8>>)>>,
    /// Size of each path that is a regular file; the error otherwise (as `FsServices::file_size`).
    sizes: Mutex<HashMap<String, Kept<u64>>>,
    /// Readers opened during the dry run (the stills the migration looked at, the media an import
    /// opens). One record per path: a file opened twice shares it.
    readers: Mutex<HashMap<String, Kept<Arc<Reads>>>>,
    /// What the dry run's fingerprints read (`Services::read_range`), by path, offset and
    /// length: turned into [`Answers::identities`] when the dry run ends.
    ranges: Mutex<HashMap<(String, u64, usize), Kept<Vec<u8>>>>,
    /// `FsServices::list_entries` answers (a dropped folder's walk), by folder.
    entries: Mutex<HashMap<String, Option<Kept<Vec<DirEntry>>>>>,
    /// Whether a path is there at all (a drop's first check), for the paths an import was given.
    exists: Mutex<HashMap<String, bool>>,
    /// Each new file's fingerprint (`relink::identity_of`), in place of the 2 MiB it is read from.
    identities: Mutex<HashMap<String, Kept<filmcraft_project::MediaIdentity>>>,
    /// Each path's spelling with its links resolved (`doc_path::spelled_out`, a `canonicalize`
    /// that asks the drive about every folder on the way): the one answer a replayed import
    /// still asked the drive for on the UI thread, once per new file (479 on a 706-file import).
    spelled: Mutex<HashMap<String, String>>,
    /// Each new file opened by the dry run, parsed (its container index read, which for a Matroska
    /// file walks every block) and fingerprinted: the replay takes it instead of parsing the file
    /// again on the UI thread (improvement spec RE-01, the import's CPU job).
    sources: Mutex<HashMap<String, (SharedSource, filmcraft_project::FileRecord)>>,
    /// `Services::file_stamp` answers: the open's look at each file a saved read names
    /// (`Session::note_saved_reads`, 479 stats on the UI thread for the lamp film before).
    stamps: Mutex<HashMap<String, Kept<Option<filmcraft_project::FileStamp>>>>,
    /// The film the dry run decoded, for the open to install (improvement spec SP-02): the open
    /// takes it instead of decoding the same bytes again on the UI thread.
    opened: Mutex<Option<Opened>>,
    /// True while the dry run runs: its readers keep what they read. A source the replay took
    /// reads on with them, and from then on nothing is kept.
    recording: Arc<AtomicBool>,
}

impl Answers {
    /// Answers for a dry run that is about to start: its readers keep what they read.
    fn recording() -> Self {
        let a = Self::default();
        a.recording.store(true, Ordering::Relaxed);
        a
    }
}

impl Drop for Answers {
    fn drop(&mut self) {
        // a source the replay took still holds its reader's record: let the kept bytes go
        for reads in lock(&self.readers).values().flatten() {
            lock(&reads.ranges).clear();
        }
    }
}

/// A decoded film, as `project_import::read` gives it, with the fingerprint of its bytes.
struct Opened {
    path: String,
    print: u64,
    loaded: filmcraft_format::Loaded,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `FsServices::file_size` and `Services::file_stamp`, the way the engine asks them, from one stat.
fn real_size_and_stamp(path: &str) -> (io::Result<u64>, io::Result<Option<filmcraft_project::FileStamp>>) {
    match std::fs::metadata(path) {
        Ok(m) => {
            let stamp = Ok(m.modified().ok().map(|t| filmcraft_project::FileStamp::new(m.len(), t)));
            let size = if m.is_file() { Ok(m.len()) } else { Err(io::Error::new(io::ErrorKind::NotFound, format!("{path} is not a file"))) };
            (size, stamp)
        }
        Err(e) => (Err(io::Error::new(e.kind(), e.to_string())), Err(e)),
    }
}

impl Answers {
    fn size(&self, path: &str) -> Option<io::Result<u64>> {
        lock(&self.sizes).get(path).map(give)
    }

    /// The size from the answers, or asked now and kept.
    fn size_or_ask(&self, path: &str) -> io::Result<u64> {
        if let Some(r) = self.size(path) {
            return r;
        }
        let (size, stamp) = real_size_and_stamp(path);
        let r = keep(size);
        let out = give(&r);
        lock(&self.sizes).insert(path.to_string(), r);
        lock(&self.stamps).entry(path.to_string()).or_insert_with(|| keep(stamp));
        out
    }

    fn stamp(&self, path: &str) -> Option<io::Result<Option<filmcraft_project::FileStamp>>> {
        lock(&self.stamps).get(path).map(give)
    }

    /// The stamp from the answers, or asked now (with the size, one stat) and kept.
    fn stamp_or_ask(&self, path: &str) -> io::Result<Option<filmcraft_project::FileStamp>> {
        if let Some(r) = self.stamp(path) {
            return r;
        }
        let _ = self.size_or_ask(path);
        if let Some(r) = self.stamp(path) {
            return r;
        }
        // a size carried from an earlier prefetch came without its stamp
        let r = keep(real_size_and_stamp(path).1);
        let out = give(&r);
        lock(&self.stamps).insert(path.to_string(), r);
        out
    }
}

enum Mode {
    /// A dry run on this thread: ask the drive, keep the answer.
    Record(Arc<Answers>),
    /// The real open on this thread: answer from what was kept.
    Replay(Arc<Answers>),
}

thread_local! {
    static MODE: RefCell<Option<Mode>> = const { RefCell::new(None) };
}

/// Sets the thread's mode for one scope and clears it after, also when the scope panics.
struct Scope;

impl Scope {
    fn enter(mode: Mode) -> Self {
        MODE.with(|m| *m.borrow_mut() = Some(mode));
        Scope
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        MODE.with(|m| *m.borrow_mut() = None);
    }
}

fn replaying() -> Option<Arc<Answers>> {
    MODE.with(|m| match &*m.borrow() {
        Some(Mode::Replay(a)) => Some(a.clone()),
        _ => None,
    })
}

// ------------------------------------------------------------------ the hooks in upstream code

/// `doc_path::absolutize`: whether `path` is a regular file.
pub(crate) fn is_file(path: &str) -> bool {
    let mode = MODE.with(|m| match &*m.borrow() {
        Some(Mode::Record(a)) => Some((a.clone(), true)),
        Some(Mode::Replay(a)) => Some((a.clone(), false)),
        None => None,
    });
    match mode {
        Some((a, true)) => a.size_or_ask(path).is_ok(),
        Some((a, false)) => a.size(path).map_or_else(|| std::path::Path::new(path).is_file(), |r| r.is_ok()),
        None => std::path::Path::new(path).is_file(),
    }
}

#[cfg(test)]
thread_local! {
    /// Spellings a replay had to ask the drive for (the test of the UI thread's drive calls).
    static SPELLED_ON_REPLAY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Reads of a file's bytes on this thread through a replay's readers: a file parsed again.
    static READ_ON_REPLAY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Films a replay took decoded from its prefetch instead of decoding them again.
    static INSTALLED_ON_REPLAY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `doc_path::spelled_out`: the path with its links resolved. Kept in a dry run, answered from
/// what was kept in a replay (asked now only for a path the dry run never spelled).
pub(crate) fn spelled(path: &str, ask: impl FnOnce() -> String) -> String {
    let mode = MODE.with(|m| match &*m.borrow() {
        Some(Mode::Record(a)) => Some((a.clone(), true)),
        Some(Mode::Replay(a)) => Some((a.clone(), false)),
        None => None,
    });
    match mode {
        Some((a, true)) => {
            let out = ask();
            lock(&a.spelled).insert(path.to_string(), out.clone());
            out
        }
        Some((a, false)) => lock(&a.spelled).get(path).cloned().unwrap_or_else(|| {
            #[cfg(test)]
            SPELLED_ON_REPLAY.with(|n| n.set(n.get() + 1));
            ask()
        }),
        None => ask(),
    }
}

/// `FsServices::file_size`: the kept answer during a replay.
pub(crate) fn replay_size(path: &str) -> Option<io::Result<u64>> {
    replaying()?.size(path)
}

/// `Services::file_stamp`: the kept answer during a replay.
pub(crate) fn replay_stamp(path: &str) -> Option<io::Result<Option<filmcraft_project::FileStamp>>> {
    replaying()?.stamp(path)
}

/// `project_import::read`: the film the prefetch decoded, and its bytes' fingerprint, during a
/// replay of its open (given once; the kept bytes go with it).
pub(crate) fn replay_loaded(path: &str) -> Option<(u64, filmcraft_format::Loaded)> {
    let a = replaying()?;
    let mut slot = lock(&a.opened);
    if slot.as_ref().is_none_or(|o| o.path != path) {
        return None;
    }
    let opened = slot.take()?;
    drop(slot);
    let mut bytes = lock(&a.project);
    if bytes.as_ref().is_some_and(|(p, _)| *p == opened.path) {
        *bytes = None;
    }
    #[cfg(test)]
    INSTALLED_ON_REPLAY.with(|n| n.set(n.get() + 1));
    Some((opened.print, opened.loaded))
}

/// `FsServices::read_file_bounded`: the project file's bytes during a replay (given once).
pub(crate) fn replay_file(path: &str, max: u64) -> Option<io::Result<Vec<u8>>> {
    let a = replaying()?;
    let mut slot = lock(&a.project);
    match &*slot {
        Some((p, Ok(bytes))) if p == path && bytes.len() as u64 <= max => {}
        Some((p, Err(_))) if p == path => {}
        _ => return None,
    }
    slot.take().map(|(_, r)| give(&r))
}

/// `FsServices::reader`: a reader that answers from the dry run's reads during a replay. Kept
/// for the whole replay: an import opens a file twice (whether it can, then for real).
pub(crate) fn replay_reader(path: &str) -> Option<io::Result<SharedReader>> {
    let a = replaying()?;
    let kept = lock(&a.readers).get(path).cloned()?;
    Some(give(&kept).map(|reads| Arc::new(ReplayReader { path: path.to_string(), reads, real: Mutex::new(None) }) as SharedReader))
}

/// `MediaPool::open_file_recorded` in a dry run: keep the source it opened and its record.
pub(crate) fn keep_source(path: &str, src: &SharedSource, record: &filmcraft_project::FileRecord) {
    let a = MODE.with(|m| match &*m.borrow() {
        Some(Mode::Record(a)) => Some(a.clone()),
        _ => None,
    });
    if let Some(a) = a {
        lock(&a.sources).insert(path.to_string(), (src.clone(), record.clone()));
    }
}

/// `MediaPool::open_file_recorded` in a replay: the source the dry run opened, taken (an import
/// opens each new file once).
pub(crate) fn replay_source(path: &str) -> Option<(SharedSource, filmcraft_project::FileRecord)> {
    lock(&replaying()?.sources).remove(path)
}

/// `relink::identity_of`: the kept fingerprint during a replay.
pub(crate) fn replay_identity(path: &str) -> Option<io::Result<filmcraft_project::MediaIdentity>> {
    replaying()?.identities.lock().unwrap_or_else(PoisonError::into_inner).get(path).map(give)
}

/// The dry run's sizes and ranges as host services: what `relink::identity_of` reads.
struct KeptRanges<'a>(&'a Answers);

impl Services for KeptRanges<'_> {
    fn read_file(&self, _path: &str) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn write_file(&self, _path: &str, _data: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn file_size(&self, path: &str) -> io::Result<u64> {
        self.0.size(path).unwrap_or_else(|| Err(io::ErrorKind::NotFound.into()))
    }
    fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        lock(&self.0.ranges).get(&(path.to_string(), offset, len)).map_or_else(|| Err(io::ErrorKind::NotFound.into()), give)
    }
}

/// Fingerprints in place of the bytes they were read from: an import reads 2 MiB of every new
/// file for its fingerprint, and a drop of 500 files would otherwise hold a gigabyte until its
/// replay. A fingerprint the kept bytes cannot give is left to the drive.
fn compact(a: &Answers) {
    let paths: std::collections::BTreeSet<String> = lock(&a.ranges).keys().map(|k| k.0.clone()).collect();
    for path in paths {
        if let Ok(id) = crate::relink::identity_of(&KeptRanges(a), &path) {
            lock(&a.identities).insert(path.clone(), Ok(id));
            lock(&a.ranges).retain(|k, _| k.0 != path);
        }
    }
}

/// `FsServices::list_entries`: the kept listing during a replay.
pub(crate) fn replay_entries(dir: &str) -> Option<Option<io::Result<Vec<DirEntry>>>> {
    replaying()?.entries.lock().unwrap_or_else(PoisonError::into_inner).get(dir).map(|e| e.as_ref().map(give))
}

/// `Path::exists`, answered from an import's prefetch while it replays (a drop checks every
/// path it was given before it imports).
pub fn exists(path: &str) -> bool {
    replaying().and_then(|a| lock(&a.exists).get(path).copied()).unwrap_or_else(|| std::path::Path::new(path).exists())
}

// ------------------------------------------------------------------ readers

/// Wraps the drive's reader during the dry run and keeps what was read.
struct RecordReader {
    inner: SharedReader,
    reads: Arc<Reads>,
    recording: Arc<AtomicBool>,
}

impl ByteReader for RecordReader {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.inner.read_at(offset, buf)?;
        if self.recording.load(Ordering::Relaxed) {
            lock(&self.reads.ranges).insert((offset, buf.len()), buf.to_vec());
        }
        Ok(())
    }
}

/// Answers from the dry run's reads; a range it does not have is read from the file.
struct ReplayReader {
    path: String,
    reads: Arc<Reads>,
    real: Mutex<Option<SharedReader>>,
}

impl ByteReader for ReplayReader {
    fn len(&self) -> u64 {
        self.reads.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        #[cfg(test)]
        READ_ON_REPLAY.with(|n| n.set(n.get() + 1));
        if let Some(kept) = lock(&self.reads.ranges).get(&(offset, buf.len())) {
            buf.copy_from_slice(kept);
            return Ok(());
        }
        let mut real = lock(&self.real);
        let reader = match &*real {
            Some(r) => r.clone(),
            None => {
                let r: SharedReader = Arc::new(filmcraft_media::reader::FileReader::open(std::path::Path::new(&self.path))?);
                *real = Some(r.clone());
                r
            }
        };
        reader.read_at(offset, buf)
    }
}

// ------------------------------------------------------------------ the dry run's services

/// The host's services for the dry run: sizes and readers are kept, the rest passes through.
struct Recording {
    inner: Arc<dyn Services>,
    answers: Arc<Answers>,
    progress: Arc<Progress>,
}

impl Services for Recording {
    fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn read_file_bounded(&self, path: &str, max: u64) -> io::Result<Vec<u8>> {
        self.inner.read_file_bounded(path, max)
    }
    fn write_file(&self, _path: &str, _data: &[u8]) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "a dry run writes nothing"))
    }
    fn file_size(&self, path: &str) -> io::Result<u64> {
        self.answers.size_or_ask(path)
    }
    fn file_stamp(&self, path: &str) -> io::Result<Option<filmcraft_project::FileStamp>> {
        self.answers.stamp_or_ask(path)
    }
    fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let r = keep(self.inner.read_range(path, offset, len));
        let out = give(&r);
        lock(&self.answers.ranges).insert((path.to_string(), offset, len), r);
        out
    }
    fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        let opened = self.inner.reader(path)?;
        self.progress.done.fetch_add(1, Ordering::Relaxed);
        let mut readers = lock(&self.answers.readers);
        let kept = keep(opened).map(|inner| {
            // a second open of the same file adds its reads to the first one's record
            let reads = match readers.get(path) {
                Some(Ok(reads)) => reads.clone(),
                _ => Arc::new(Reads { len: inner.len(), ranges: Mutex::default() }),
            };
            (inner, reads)
        });
        readers.insert(path.to_string(), kept.as_ref().map(|(_, reads)| reads.clone()).map_err(Clone::clone));
        drop(readers);
        let recording = self.answers.recording.clone();
        Some(kept.map(|(inner, reads)| Arc::new(RecordReader { inner, reads, recording }) as SharedReader).map_err(|(kind, text)| io::Error::new(kind, text)))
    }
    fn list_dir(&self, dir: &str) -> Option<io::Result<Vec<String>>> {
        self.inner.list_dir(dir)
    }
    fn file_loader(&self) -> Option<filmcraft_media::sequence::FrameLoader> {
        self.inner.file_loader()
    }
    fn list_entries(&self, dir: &str) -> Option<io::Result<Vec<DirEntry>>> {
        let r = self.inner.list_entries(dir).map(keep);
        let out = r.as_ref().map(give);
        lock(&self.answers.entries).insert(dir.to_string(), r);
        out
    }
    fn volumes(&self) -> Vec<crate::media_browser::Volume> {
        self.inner.volumes()
    }
    fn home_dir(&self) -> Option<String> {
        self.inner.home_dir()
    }
}

// ------------------------------------------------------------------ the public face

/// Where a [`prefetch`] is: the stage and how many of how many (for the progress the UI draws).
#[derive(Default)]
pub struct Progress {
    pub stage: AtomicU8,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
}

/// [`Progress::stage`] values.
pub const STAGE_READ: u8 = 0;
pub const STAGE_CHECK: u8 = 1;
pub const STAGE_STILLS: u8 = 2;
pub const STAGE_DONE: u8 = 3;

impl Progress {
    fn stage(&self, stage: u8, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.stage.store(stage, Ordering::Relaxed);
    }
}

/// The answers of one [`prefetch`], for [`replay`].
pub struct Prefetched {
    answers: Arc<Answers>,
    /// Media and proxy files the project names.
    pub files: usize,
}

/// Threads that stat the media files side by side.
const STAT_THREADS: usize = 8;

/// Every file a film can ask the drive about: each stored path and the absolute one saved beside
/// it, resolved against the film's own file.
fn media_files(project: &filmcraft_project::Project, path: Option<&str>) -> Vec<String> {
    let document = path.map(std::path::Path::new);
    let mut files: Vec<String> = Vec::new();
    for (id, item) in &project.items {
        let Some(m) = item.as_media() else { continue };
        let saved = project.saved_media_paths.get(id);
        let stored = [Some(&m.media), m.proxy.as_ref()].into_iter().flatten().filter_map(|r| match r {
            MediaRef::File { path } => Some(path.as_str()),
            _ => None,
        });
        let saved = saved.into_iter().flat_map(|e| [e.media.as_deref(), e.proxy.as_deref()]).flatten();
        files.extend(stored.chain(saved).filter_map(|p| crate::doc_path::resolve(p, document).ok()));
    }
    files.sort_unstable();
    files.dedup();
    files
}

/// Ask the drive for the size of every file, [`STAT_THREADS`] at a time, and keep the answers.
fn stat_all(answers: &Answers, files: &[String], progress: &Progress) {
    each_side_by_side(files, |file| {
        let _ = answers.size_or_ask(file);
        progress.done.fetch_add(1, Ordering::Relaxed);
    });
}

/// `ask` for every file, [`STAT_THREADS`] at a time.
fn each_side_by_side(files: &[String], ask: impl Fn(&String) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..STAT_THREADS.min(files.len()) {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    ask(file);
                }
            });
        }
    });
}

/// What `Session::note_saved_reads` asks at the open, asked side by side and kept: the stamp and
/// the spelling (`doc_path::spelled_out`) of every file a saved read names.
fn ask_saved_reads(answers: &Arc<Answers>, project: &filmcraft_project::Project, pool: &crate::MediaPool) {
    let mut files: Vec<String> = project
        .items
        .values()
        .filter_map(|i| i.as_media())
        .filter_map(|m| match (&m.media, &m.last_read) {
            (MediaRef::File { path }, Some(_)) => pool.follow(path).ok(),
            _ => None,
        })
        .collect();
    files.sort_unstable();
    files.dedup();
    each_side_by_side(&files, |file| {
        let _ = answers.stamp_or_ask(file);
        let _scope = Scope::enter(Mode::Record(answers.clone()));
        let _ = crate::doc_path::spelled_out(file);
    });
}

/// Ask the drive everything `file.open` of `path` will ask. Call on a worker thread: it blocks
/// for as long as the drive takes. `find_media` is the `media.findMedia` preference.
pub fn prefetch(services: Arc<dyn Services>, find_media: &str, path: &str, progress: &Arc<Progress>) -> Prefetched {
    let answers = Arc::new(Answers::recording());
    progress.stage(STAGE_READ, 0);
    let bytes = keep(services.read_file_bounded(path, filmcraft_format::MAX_PROJECT_BYTES));
    let decoded = bytes.as_ref().ok().and_then(|b| filmcraft_format::decode(b).ok().map(|l| (crate::hyprcut_disk::fingerprint(b), l)));
    *lock(&answers.project) = Some((path.to_string(), bytes));
    let Some((print, loaded)) = decoded else {
        // unreadable or not a project: the real open says why, from the kept answer
        progress.stage(STAGE_DONE, 0);
        return Prefetched { answers, files: 0 };
    };
    // The film as decoded goes to the open (SP-02); the dry run works on a copy.
    let mut project = loaded.project.clone();
    *lock(&answers.opened) = Some(Opened { path: path.to_string(), print, loaded });
    let files = media_files(&project, Some(path));
    progress.stage(STAGE_CHECK, files.len());
    stat_all(&answers, &files, progress);

    // The open's own code on a copy, so whatever else it asks is kept too.
    {
        let _scope = Scope::enter(Mode::Record(answers.clone()));
        crate::doc_path::absolutize(&mut project, Some(path), crate::doc_path::FindMedia::from_pref(find_media));
    }
    let pool = crate::MediaPool::default();
    pool.add_stored(&project, Some(path));
    let stills = project.items.values().filter_map(|i| i.as_media()).filter(|m| m.info.kind == filmcraft_media::MediaKind::Still).count();
    progress.stage(STAGE_STILLS, stills);
    let recording = Recording { inner: services, answers: answers.clone(), progress: progress.clone() };
    crate::still_migration::migrate_legacy_still_sizes(&mut project, &pool, &recording, |_| {});
    let _ = crate::relink::scan(&project, &pool, &recording);
    ask_saved_reads(&answers, &project, &pool);
    progress.stage(STAGE_DONE, 0);
    Prefetched { answers, files: files.len() }
}

/// What an import runs on: the open film as it is now (cheap to take: the project is shared).
pub struct Film {
    pub project: Arc<filmcraft_project::Project>,
    pub state: crate::EditorState,
    pub prefs: crate::autosave::Preferences,
    pub path: Option<String>,
}

impl Film {
    pub fn of(s: &crate::Session) -> Self {
        Self { project: s.project.clone(), state: s.state.clone(), prefs: s.prefs.clone(), path: s.path.clone() }
    }
}

/// Ask the drive everything `command` (an import: `file.import`, `edit.pasteMedia`,
/// `mediaBrowser.import`, `hyprcut.kit.add`) will ask when it runs on `film`. Call on a worker.
///
/// The command runs here for real, on a copy of the film in a session of its own whose host
/// services keep every answer; nothing it does reaches the open film. The copy imports without
/// Ingest (no copying or transcoding) and without automatic transcription, and it cannot write
/// files. `paths` are the paths the caller was given: whether each is there is kept too. Then
/// [`replay`] runs the same command on the UI thread, where the drive's answers are waiting.
pub fn prefetch_import(services: Arc<dyn Services>, film: Film, command: &str, params: &Value, paths: &[String]) -> Prefetched {
    let answers = Arc::new(Answers::recording());
    lock(&answers.exists).extend(paths.iter().map(|p| (p.clone(), std::path::Path::new(p).exists())));
    let recording: Arc<dyn Services> = Arc::new(Recording { inner: services, answers: answers.clone(), progress: Arc::default() });
    let mut s = crate::Session::new(recording);
    let mut project = film.project;
    let p = Arc::make_mut(&mut project);
    p.settings.ingest.enabled = false;
    s.project = project;
    s.state = film.state;
    s.prefs = film.prefs;
    s.prefs.media_analysis.auto_transcribe = false;
    s.path = film.path;
    s.media.add_stored(&s.project, s.path.as_deref());
    // the import ends with a missing-media scan of the whole film: ask about its files side by
    // side first, as the open does, or a long film's scan stats them one at a time
    stat_all(&answers, &media_files(&s.project, s.path.as_deref()), &Progress::default());
    let files = lock(&answers.exists).len();
    {
        let _scope = Scope::enter(Mode::Record(answers.clone()));
        if let Err(e) = s.execute(command, params.clone()) {
            // the real run gives the same error from the kept answers
            log::debug!("import prefetch: {command}: {e}");
        }
    }
    answers.recording.store(false, Ordering::Relaxed);
    compact(&answers);
    Prefetched { answers, files }
}

impl Prefetched {
    /// Take on what `earlier` knew about files this prefetch did not ask about. Imports queue: an
    /// import asked for while an earlier one waits for its worker ran its dry run without the
    /// earlier one's files, which its missing-media scan then finds in the film.
    pub fn carry(&self, earlier: &Prefetched) {
        let had = lock(&earlier.answers.sizes).clone();
        let mut sizes = lock(&self.answers.sizes);
        for (path, size) in had {
            sizes.entry(path).or_insert(size);
        }
        drop(sizes);
        let had = lock(&earlier.answers.spelled).clone();
        let mut spelled = lock(&self.answers.spelled);
        for (path, out) in had {
            spelled.entry(path).or_insert(out);
        }
    }
}

/// `media.makeOffline` (`relink::make_offline`): the items just made offline join the missing
/// list, which is otherwise as it was. Stock rescans every file of the film there, on the UI thread
/// (47 drive calls and a 1 s frame on the door film on a cold drive); what else changed on the
/// drive meanwhile the media watcher reports as it does every other time. Stock rescans with the
/// skin off.
pub(crate) fn after_offline(s: &mut crate::Session, items: &[filmcraft_project::ItemId]) {
    if !crate::hyprcut_export::on() {
        crate::relink::refresh(s);
        return;
    }
    let missing = &mut s.offline.missing;
    missing.extend(items.iter().copied());
    missing.sort_unstable();
    missing.dedup();
}

/// Run `open` (the real `file.open`, on the UI thread) with the answers of a [`prefetch`].
pub fn replay<R>(prefetched: &Prefetched, open: impl FnOnce() -> R) -> R {
    let _scope = Scope::enter(Mode::Replay(prefetched.answers.clone()));
    open()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FsServices, Session};
    use serde_json::json;

    /// Counts the drive calls the open makes itself, through the host's services.
    struct Counting {
        calls: AtomicUsize,
    }

    impl Services for Counting {
        fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.read_file(path)
        }
        fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
            FsServices.write_file(path, data)
        }
        fn file_size(&self, path: &str) -> io::Result<u64> {
            if let Some(r) = replay_size(path) {
                return r;
            }
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.file_size(path)
        }
        fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.read_range(path, offset, len)
        }
        fn file_stamp(&self, path: &str) -> io::Result<Option<filmcraft_project::FileStamp>> {
            if let Some(r) = replay_stamp(path) {
                return r;
            }
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.file_stamp(path)
        }
        fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
            if let Some(r) = replay_reader(path) {
                return Some(r);
            }
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.reader(path)
        }
        fn list_entries(&self, dir: &str) -> Option<io::Result<Vec<DirEntry>>> {
            if let Some(r) = replay_entries(dir) {
                return r;
            }
            self.calls.fetch_add(1, Ordering::Relaxed);
            FsServices.list_entries(dir)
        }
    }

    /// A one-sample WAV at `path`.
    fn wav(path: &std::path::Path) {
        let mut b = b"RIFF".to_vec();
        b.extend(38u32.to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(48_000u32.to_le_bytes());
        b.extend(96_000u32.to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend(2u32.to_le_bytes());
        b.extend([0, 0]);
        std::fs::write(path, b).unwrap();
    }

    fn film_with_media(dir: &std::path::Path, clips: usize) -> String {
        let mut s = Session::default();
        for i in 0..clips {
            let wav = dir.join(format!("clip{i}.wav"));
            // a one-sample 16-bit mono WAV
            let mut b = b"RIFF".to_vec();
            b.extend(38u32.to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend([1, 0, 1, 0]);
            b.extend(48_000u32.to_le_bytes());
            b.extend(96_000u32.to_le_bytes());
            b.extend([2, 0, 16, 0]);
            b.extend(b"data");
            b.extend(2u32.to_le_bytes());
            b.extend([0, 0]);
            std::fs::write(&wav, b).unwrap();
            s.execute("file.import", json!({"paths": [wav.to_str().unwrap()]})).unwrap();
        }
        let film = dir.join("film.fcproj");
        s.execute("file.saveAs", json!({"path": film.to_str().unwrap()})).unwrap();
        film.to_str().unwrap().to_string()
    }

    /// The point of the module: after a prefetch, the open asks the drive nothing about the media,
    /// and opens the same project as an open without one.
    #[test]
    fn an_open_after_a_prefetch_asks_the_drive_nothing_and_opens_the_same_film() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 3);

        let mut plain = Session::default();
        let counting = Arc::new(Counting { calls: AtomicUsize::new(0) });
        plain.services = counting.clone();
        plain.execute("file.open", json!({"path": film})).unwrap();
        let asked_plain = counting.calls.load(Ordering::Relaxed);
        assert!(asked_plain >= 3, "an open asks about every media file: {asked_plain}");

        let progress = Arc::new(Progress::default());
        let fetched = prefetch(Arc::new(FsServices), "relativeFirst", &film, &progress);
        assert_eq!(fetched.files, 3);
        assert_eq!(progress.stage.load(Ordering::Relaxed), STAGE_DONE);
        let mut ahead = Session::default();
        let counting = Arc::new(Counting { calls: AtomicUsize::new(0) });
        ahead.services = counting.clone();
        let answer = replay(&fetched, || ahead.execute("file.open", json!({"path": film}))).unwrap();
        assert_eq!(answer["missingMedia"], json!(0));
        // the project file itself is read through `read_file` by this test's services (one call)
        assert!(counting.calls.load(Ordering::Relaxed) < asked_plain, "the media answers came from the prefetch");
        assert_eq!(ahead.project.items.len(), plain.project.items.len());
        let paths = |s: &Session| s.project.items.values().filter_map(|i| i.as_media()).map(|m| format!("{:?}", m.media)).collect::<Vec<_>>();
        assert_eq!(paths(&ahead), paths(&plain));
        // and the replay ended with the open
        assert!(replay_size(&film).is_none());
    }

    /// SP-02: the open installs the film the prefetch decoded (no second decode on the UI thread),
    /// and it is the film a plain open gives. A film saved with read records (every import keeps
    /// one) opens without a single drive call: the stamps and spellings its saved reads need were
    /// asked on the worker.
    #[test]
    fn an_open_after_a_prefetch_installs_the_decoded_film_and_asks_the_drive_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 3);
        let mut plain = Session::default();
        plain.execute("file.open", json!({"path": film})).unwrap();
        let with_reads = plain.project.items.values().filter_map(|i| i.as_media()).filter(|m| m.last_read.is_some()).count();
        assert!(with_reads >= 3, "the film keeps a read per file: {with_reads}");

        let fetched = prefetch(Arc::new(FsServices), "relativeFirst", &film, &Arc::new(Progress::default()));
        let mut ahead = Session::default();
        let counting = Arc::new(Counting { calls: AtomicUsize::new(0) });
        ahead.services = counting.clone();
        INSTALLED_ON_REPLAY.with(|n| n.set(0));
        SPELLED_ON_REPLAY.with(|n| n.set(0));
        replay(&fetched, || ahead.execute("file.open", json!({"path": film}))).unwrap();
        assert_eq!(INSTALLED_ON_REPLAY.with(std::cell::Cell::get), 1, "the open took the decoded film");
        assert_eq!(SPELLED_ON_REPLAY.with(std::cell::Cell::get), 0, "no spelling asked on the UI thread");
        assert_eq!(counting.calls.load(Ordering::Relaxed), 0, "neither the film nor its media were asked again");
        assert_eq!(*ahead.project, *plain.project, "the same film as a plain open");
        assert_eq!(ahead.media_stamps.len(), plain.media_stamps.len(), "the same saved reads kept");
        // a second open of the same path without a prefetch decodes as before
        INSTALLED_ON_REPLAY.with(|n| n.set(0));
        ahead.execute("file.open", json!({"path": film, "force": true})).unwrap();
        assert_eq!(INSTALLED_ON_REPLAY.with(std::cell::Cell::get), 0);
    }

    /// Make Offline asks the drive nothing (stock rescanned every file on the UI thread), and the
    /// missing list it leaves is the one a full scan gives.
    #[test]
    fn make_offline_asks_the_drive_nothing_and_lists_what_a_scan_lists() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 3);
        let (mut s, counting) = open_counting(&film);
        let first = *s.project.items.iter().find(|(_, it)| it.as_media().is_some()).unwrap().0;
        s.execute("media.makeOffline", json!({"items": [first.0]})).unwrap();
        assert_eq!(counting.calls.load(Ordering::Relaxed), 0, "no drive call");
        let after = s.offline.missing.clone();
        assert_eq!(after, [first]);
        crate::relink::refresh(&mut s);
        assert_eq!(s.offline.missing, after, "what a full scan lists");
    }

    /// An open film with its own counting services: the drive calls an import makes on it.
    fn open_counting(film: &str) -> (Session, Arc<Counting>) {
        let mut s = Session::default();
        let counting = Arc::new(Counting { calls: AtomicUsize::new(0) });
        s.services = counting.clone();
        s.execute("file.open", json!({"path": film})).unwrap();
        counting.calls.store(0, Ordering::Relaxed);
        (s, counting)
    }

    /// The import's point: after a prefetch of an import, the import on the UI thread asks the
    /// drive nothing, and gives the film what an import without one gives it.
    #[test]
    fn an_import_after_a_prefetch_asks_the_drive_nothing_and_imports_the_same() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 3);
        let new: Vec<String> = (0..2).map(|i| temp.path().join(format!("new{i}.wav"))).inspect(|p| wav(p)).map(|p| p.to_str().unwrap().to_string()).collect();
        let folder = temp.path().join("kit");
        std::fs::create_dir(&folder).unwrap();
        wav(&folder.join("a.wav"));
        let folder = folder.to_str().unwrap().to_string();
        for (cmd, params, paths) in [
            ("file.import", json!({"paths": new}), new.clone()),
            ("mediaBrowser.import", json!({"paths": [folder], "imageSequence": false}), vec![folder.clone()]),
        ] {
            let (mut plain, counting) = open_counting(&film);
            let a = plain.execute(cmd, params.clone()).unwrap();
            assert!(counting.calls.load(Ordering::Relaxed) > 0, "{cmd}: an import asks the drive");

            let (mut ahead, counting) = open_counting(&film);
            let fetched = prefetch_import(Arc::new(FsServices), Film::of(&ahead), cmd, &params, &paths);
            assert!(lock(&fetched.answers.ranges).is_empty(), "{cmd}: fingerprints are kept, not the 2 MiB they came from");
            let spelled = lock(&fetched.answers.spelled).len();
            assert!(spelled >= paths.len(), "{cmd}: the dry run kept how each new path is spelled out ({spelled})");
            SPELLED_ON_REPLAY.with(|n| n.set(0));
            let b = replay(&fetched, || ahead.execute(cmd, params.clone())).unwrap();
            assert_eq!(counting.calls.load(Ordering::Relaxed), 0, "{cmd}: the import's answers came from the prefetch");
            assert_eq!(SPELLED_ON_REPLAY.with(std::cell::Cell::get), 0, "{cmd}: no path was spelled out on the drive again (a realpath on the UI thread)");
            assert_eq!(a["errors"], b["errors"]);
            let media = |s: &Session| {
                let mut m: Vec<String> =
                    s.project.items.values().filter_map(|i| i.as_media()).map(|m| format!("{:?} {:?} {:?}", m.media, m.identity, m.info.duration)).collect();
                m.sort();
                m
            };
            assert_eq!(media(&ahead), media(&plain), "{cmd}");
            assert!(media(&ahead).len() > 3, "{cmd}: something was imported");
        }
    }

    /// The import's CPU job (RE-01): each new file is parsed and fingerprinted by the dry run on
    /// the worker, and the import on the UI thread takes those sources instead of parsing again.
    #[test]
    fn a_replayed_import_parses_no_file_again() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 2);
        let new: Vec<String> = (0..3).map(|i| temp.path().join(format!("new{i}.wav"))).inspect(|p| wav(p)).map(|p| p.to_str().unwrap().to_string()).collect();
        let params = json!({"paths": new});
        let (mut ahead, _) = open_counting(&film);
        let before = ahead.project.items.len();
        let fetched = prefetch_import(Arc::new(FsServices), Film::of(&ahead), "file.import", &params, &new);
        assert_eq!(lock(&fetched.answers.sources).len(), new.len(), "the dry run kept every file it opened");
        READ_ON_REPLAY.with(|n| n.set(0));
        let r = replay(&fetched, || ahead.execute("file.import", params.clone())).unwrap();
        assert_eq!(READ_ON_REPLAY.with(std::cell::Cell::get), 0, "no file was read to be parsed on the UI thread");
        assert!(lock(&fetched.answers.sources).is_empty(), "the import took every kept source");
        assert_eq!(ahead.project.items.len(), before + new.len(), "{r}");
        // and the sources it took read the files
        let item = filmcraft_project::ItemId(r["items"][0].as_u64().unwrap());
        assert!(ahead.media.source_for(&ahead.project, item, &*ahead.services).is_some());
    }

    /// A file that went missing is still found missing: the kept answer is the drive's answer.
    #[test]
    fn a_missing_file_stays_missing_through_a_prefetch() {
        let temp = tempfile::tempdir().unwrap();
        let film = film_with_media(temp.path(), 2);
        std::fs::remove_file(temp.path().join("clip1.wav")).unwrap();
        let fetched = prefetch(Arc::new(FsServices), "relativeFirst", &film, &Arc::new(Progress::default()));
        let mut s = Session::default();
        let answer = replay(&fetched, || s.execute("file.open", json!({"path": film}))).unwrap();
        assert_eq!(answer["missingMedia"], json!(1));
    }

    /// No project there: the open fails with the drive's own error, not a made-up one.
    #[test]
    fn a_film_that_is_not_there_fails_the_way_it_did() {
        let temp = tempfile::tempdir().unwrap();
        let film = temp.path().join("gone.fcproj").to_str().unwrap().to_string();
        let fetched = prefetch(Arc::new(FsServices), "relativeFirst", &film, &Arc::new(Progress::default()));
        let mut s = Session::default();
        let plain = Session::default().execute("file.open", json!({"path": film})).unwrap_err().to_string();
        let ahead = replay(&fetched, || s.execute("file.open", json!({"path": film}))).unwrap_err().to_string();
        assert_eq!(ahead, plain);
    }
}
