// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each media file's index bytes kept on disk (Jesper Makes fork, 18 Dec 2026), so a long film's
//! second open on a network drive does not read every file's header and index again.
//!
//! The media opener (`hyprcut_load.rs`, threads `hyprcut-open-*`) opens every file of a film
//! before the load is ready. On a cold network drive a file costs a stat, an open and 5 to 11
//! reads of its header and index (our design notes on the media index, 18 Dec 2026, have the split): about
//! 190 ms, and 575 files are half a minute. The container parsing itself lives in craft-libs and
//! is not touched here (AGENTS.md rule 9): what is kept is the **bytes** the parse read, by
//! offset, so this works the same for every container and never stores a parsed structure.
//!
//! - **First open (a miss).** The opener's services ([`wrap`]) hand the pool a reader that
//!   records every range read while the file is opened. When the open is done ([`settle`]) the
//!   ranges go to `<data dir>/media-index/<hash>.index`, and the reader stops recording.
//! - **Next open (a hit).** One stat of the file. When its path, size and modification time match
//!   a kept file, the pool gets a reader that serves the open's reads from the kept bytes and
//!   does not open the file at all. When the open is done the kept bytes are let go (they are
//!   not held for the session), and a background thread (`hyprcut-index-warm-*`) opens the real
//!   file, so the first frame played does not wait for an open either.
//! - **A changed file is a changed file.** The key is the path, size and modification time from
//!   a stat in the worker, and the whole key text is compared on read. The real file a hit opens
//!   later must have that very size and time (the open file's own stat, not a look at its path);
//!   otherwise every read that is not kept fails, and nothing of the other file is ever read as
//!   this one. A miss records only when the held file's stat equals the stat it was looked up by.
//! - **Rule 7.** Everything here runs on the opener's workers and the warm threads. [`wrap`] runs
//!   on the UI thread and only reads the session and joins a path.
//!
//! `HYPRCUT_MEDIA_INDEX=off` turns it off for an A/B run; with the skin off it is off too.
#![cfg(not(target_arch = "wasm32"))]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock, Weak};
use std::time::SystemTime;

use filmcraft_engine::Services;
use filmcraft_engine::media_browser::{DirEntry, Volume};
use filmcraft_media::{ByteReader, SharedReader};

use crate::hyprcut_disk_cache as disk;

/// The folder inside the data dir.
const FOLDER: &str = "media-index";
/// The most bytes kept of one file: an open that reads more (a format read whole, a long MP3) is
/// not kept. A camera MP4's index is 2 to 3 MB.
const MAX_KEPT: u64 = 4 << 20;
/// The file format: a file of another version is a miss. The payload is bytes.
const FORMAT: disk::Format = disk::Format { magic: b"TKGINDEX", version: 1, ext: "index", unit: 1, max_units: MAX_KEPT + (1 << 20) };
/// The most the folder holds before the least recently used files are removed. It must hold a
/// whole long film: an open goes through a film's files in the same order each time, so with a
/// cap below one film every file is evicted just before it is asked for and nothing ever hits
/// (seen in the lab at 256 MiB: the cabin's 575 files want about 400 MB).
const CAP: u64 = 1 << 30;
/// Threads that open the real files behind hits, after the open.
const WARMERS: usize = 2;

/// Whether `HYPRCUT_MEDIA_INDEX=off` is set (read once).
fn switched_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("HYPRCUT_MEDIA_INDEX").is_ok_and(|v| v == "off"))
}

/// The index folder of `app`'s session, when the index is on (skin on, switch not off, a data dir).
fn folder(app: &crate::FilmcraftApp) -> Option<PathBuf> {
    let p = app.session.persistence.as_ref()?;
    (crate::hyprcut::enabled() && !switched_off()).then(|| p.data_dir.join(FOLDER))
}

/// The opener's services for `app`'s session: the session's own, with readers that go through
/// the index on disk. UI thread, no drive call. With the skin off, the switch off or no data dir,
/// the session's services as they are.
pub fn wrap(app: &crate::FilmcraftApp) -> Arc<dyn Services> {
    let inner = app.session.services.clone();
    match folder(app) {
        Some(dir) => Arc::new(Indexing { inner, dir }),
        None => inner,
    }
}

/// Opener workers while the index is on: a hit asks the drive only for a file's metadata, so
/// more go at once. Opens that read a file (misses) still go at most [`MISS_SLOTS`] at a time,
/// as many as the opener ran before, so a first open never makes a spinning disk seek harder.
const WIDE: usize = 12;
const MISS_SLOTS: usize = 4;
/// The longest a miss waits for a slot.
const SLOT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// How many opener workers to start (one line in `hyprcut_load.rs`): `narrow`, the opener's own
/// count, or [`WIDE`] while the index is on. UI thread, no drive call.
pub fn workers(app: &crate::FilmcraftApp, narrow: usize) -> usize {
    if folder(app).is_some() { WIDE.max(narrow) } else { narrow }
}

/// Misses reading their file now.
static MISSES: Mutex<usize> = Mutex::new(0);
static MISS_FREE: Condvar = Condvar::new();

thread_local! {
    /// Whether this worker holds a miss slot (until [`settle`]).
    static HOLDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Waits for a miss slot, unless this worker holds one already. Never for long: a slot that was
/// never given back (a worker that died in an open) must not stop the opener, so after
/// [`SLOT_WAIT`] the open goes ahead anyway.
fn take_slot() {
    if HOLDS.with(|h| h.get()) {
        return;
    }
    let until = std::time::Instant::now() + SLOT_WAIT;
    let mut g = MISSES.lock().unwrap_or_else(PoisonError::into_inner);
    while *g >= MISS_SLOTS {
        let Some(left) = until.checked_duration_since(std::time::Instant::now()) else { break };
        g = MISS_FREE.wait_timeout(g, left).unwrap_or_else(PoisonError::into_inner).0;
    }
    *g += 1;
    HOLDS.with(|h| h.set(true));
}

fn give_slot() {
    if HOLDS.with(|h| h.replace(false)) {
        let mut g = MISSES.lock().unwrap_or_else(PoisonError::into_inner);
        *g = g.saturating_sub(1);
        MISS_FREE.notify_one();
    }
}

/// The host's services, with [`Services::reader`] going through the index in `dir`.
pub(crate) struct Indexing {
    inner: Arc<dyn Services>,
    dir: PathBuf,
}

/// What a file looked like when it was looked up: its size and modification time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Looked {
    len: u64,
    modified: SystemTime,
}

impl Looked {
    /// One stat of `path` (the drive is asked); `None` for anything that is not a plain file.
    fn at(path: &str) -> Option<Looked> {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then_some(())?;
        Some(Looked { len: meta.len(), modified: meta.modified().ok()? })
    }

    /// Whether the open `reader` holds the file looked at (its own stat, not its path's).
    fn is(&self, reader: &dyn ByteReader) -> bool {
        reader.len() == self.len && reader.modified() == Some(self.modified)
    }

    fn key(&self, path: &str) -> String {
        let stamp = filmcraft_project::FileStamp::new(self.len, self.modified);
        format!("tokigami media index\nfile={path}\nsize={}\nmodified={}\n", stamp.size, stamp.modified)
    }
}

impl Indexing {
    #[cfg(test)]
    pub(crate) fn new(inner: Arc<dyn Services>, dir: PathBuf) -> Self {
        Self { inner, dir }
    }

    /// The reader for `path`: from the index when it holds this very file, else the host's,
    /// recording what the open reads. Runs on the opener's worker.
    fn indexed_reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        let Some(looked) = Looked::at(path) else {
            take_slot();
            return self.inner.reader(path);
        };
        let key = looked.key(path);
        let file = disk::file_for(&FORMAT, &self.dir, &key);
        if let Some(kept) = disk::load(&FORMAT, &file, &key).and_then(|p| Kept::decode(&p, looked.len)) {
            disk::touch(&file);
            let ix = Arc::new(Indexed {
                path: path.to_string(),
                looked,
                kept: RwLock::new(Some(Arc::new(kept))),
                real: Mutex::new(None),
                inner: self.inner.clone(),
            });
            OPENED.with(|o| o.borrow_mut().push(Opened::Served(ix.clone())));
            return Some(Ok(ix));
        }
        take_slot();
        let real = match self.inner.reader(path)? {
            Ok(r) => r,
            Err(e) => return Some(Err(e)),
        };
        if !looked.is(&*real) {
            return Some(Ok(real)); // the file changed between the look and the open: keep nothing
        }
        let rec = Arc::new(Recording {
            inner: real,
            on: AtomicBool::new(true),
            spoilt: AtomicBool::new(false),
            held: AtomicU64::new(0),
            reads: Mutex::new(Vec::new()),
        });
        OPENED.with(|o| o.borrow_mut().push(Opened::Recorded { dir: self.dir.clone(), file, key, rec: rec.clone() }));
        Some(Ok(rec))
    }
}

/// The ranges kept of one file: offsets in order, none overlapping.
#[derive(Debug, PartialEq)]
struct Kept {
    ranges: Vec<(u64, Vec<u8>)>,
}

impl Kept {
    /// The kept ranges of `reads` (any order, overlaps allowed), merged.
    fn of(mut reads: Vec<(u64, Vec<u8>)>) -> Kept {
        reads.sort_by_key(|r| (r.0, std::cmp::Reverse(r.1.len())));
        let mut ranges: Vec<(u64, Vec<u8>)> = Vec::new();
        for (at, bytes) in reads {
            if let Some((start, have)) = ranges.last_mut() {
                let end = *start + have.len() as u64;
                if at <= end {
                    let skip = usize::try_from(end - at).unwrap_or(usize::MAX);
                    if let Some(more) = bytes.get(skip..) {
                        have.extend_from_slice(more);
                    }
                    continue;
                }
            }
            ranges.push((at, bytes));
        }
        Kept { ranges }
    }

    /// Fills `buf` from `offset` when one kept range holds all of it.
    fn fill(&self, offset: u64, buf: &mut [u8]) -> bool {
        let i = self.ranges.partition_point(|r| r.0 <= offset);
        let Some((start, bytes)) = i.checked_sub(1).and_then(|i| self.ranges.get(i)) else { return false };
        let Ok(from) = usize::try_from(offset - start) else { return false };
        match from.checked_add(buf.len()).and_then(|to| bytes.get(from..to)) {
            Some(have) => {
                buf.copy_from_slice(have);
                true
            }
            None => false,
        }
    }

    fn bytes(&self) -> u64 {
        self.ranges.iter().map(|r| r.1.len() as u64).sum()
    }

    /// The payload: for each range its offset and length (little-endian `u64`s), then its bytes.
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes() as usize + 16 * self.ranges.len());
        for (at, bytes) in &self.ranges {
            out.extend_from_slice(&at.to_le_bytes());
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        out
    }

    /// The ranges in `payload`, of a file `len` bytes long; `None` unless every range lies in the
    /// file, in order and apart, and the payload holds exactly them.
    fn decode(payload: &[u8], len: u64) -> Option<Kept> {
        let mut rest = payload;
        let mut ranges = Vec::new();
        let mut end = 0u64;
        while !rest.is_empty() {
            let (head, tail) = rest.split_at_checked(16)?;
            let at = u64::from_le_bytes(head.get(..8)?.try_into().ok()?);
            let n = u64::from_le_bytes(head.get(8..)?.try_into().ok()?);
            let stop = at.checked_add(n)?;
            if n == 0 || at < end || stop > len {
                return None;
            }
            let (bytes, tail) = tail.split_at_checked(usize::try_from(n).ok()?)?;
            ranges.push((at, bytes.to_vec()));
            end = stop;
            rest = tail;
        }
        Some(Kept { ranges })
    }
}

/// A file's reader during its first open: passes every read through and keeps a copy of each
/// until [`settle`] turns it off.
struct Recording {
    inner: SharedReader,
    on: AtomicBool,
    /// A read failed or the reads passed [`MAX_KEPT`]: nothing is stored.
    spoilt: AtomicBool,
    held: AtomicU64,
    reads: Mutex<Vec<(u64, Vec<u8>)>>,
}

impl ByteReader for Recording {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn modified(&self) -> Option<SystemTime> {
        self.inner.modified()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let r = self.inner.read_at(offset, buf);
        if self.on.load(Ordering::Relaxed) && !self.spoilt.load(Ordering::Relaxed) {
            let held = self.held.fetch_add(buf.len() as u64, Ordering::Relaxed) + buf.len() as u64;
            if r.is_err() || held > MAX_KEPT {
                self.spoilt.store(true, Ordering::Relaxed);
                self.reads.lock().unwrap_or_else(PoisonError::into_inner).clear();
            } else if !buf.is_empty() {
                self.reads.lock().unwrap_or_else(PoisonError::into_inner).push((offset, buf.to_vec()));
            }
        }
        r
    }
}

/// A file's reader on a hit: the open's reads come from the kept bytes, anything else from the
/// real file, opened on first need (or ahead, by a warm thread) and only if it is still the file
/// that was looked at.
struct Indexed {
    path: String,
    looked: Looked,
    /// The kept ranges until the open is done ([`settle`]).
    kept: RwLock<Option<Arc<Kept>>>,
    /// The real file: `None` until opened, then the reader or why it may not be read.
    real: Mutex<Option<Result<SharedReader, (io::ErrorKind, String)>>>,
    inner: Arc<dyn Services>,
}

impl Indexed {
    /// The real file's reader, opened now if it is not yet. Asks the drive.
    fn real(&self) -> io::Result<SharedReader> {
        let mut real = self.real.lock().unwrap_or_else(PoisonError::into_inner);
        let got = real.get_or_insert_with(|| {
            let opened = match self.inner.reader(&self.path) {
                Some(r) => r,
                None => Err(io::Error::new(io::ErrorKind::Unsupported, "no reader")),
            };
            match opened {
                Ok(r) if self.looked.is(&*r) => Ok(r),
                Ok(_) => Err((io::ErrorKind::InvalidData, format!("{}: changed since its index was kept", self.path))),
                Err(e) => Err((e.kind(), e.to_string())),
            }
        });
        got.clone().map_err(|(kind, text)| io::Error::new(kind, text))
    }
}

impl ByteReader for Indexed {
    fn len(&self) -> u64 {
        self.looked.len
    }
    fn modified(&self) -> Option<SystemTime> {
        Some(self.looked.modified)
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if let Some(kept) = self.kept.read().unwrap_or_else(PoisonError::into_inner).as_ref()
            && kept.fill(offset, buf)
        {
            return Ok(());
        }
        self.real()?.read_at(offset, buf)
    }
}

/// What the worker's current open handed out.
enum Opened {
    Recorded { dir: PathBuf, file: PathBuf, key: String, rec: Arc<Recording> },
    Served(Arc<Indexed>),
}

thread_local! {
    static OPENED: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
}

/// After the opener's `source_for` (one line in `hyprcut_load.rs`): the open is done. What it
/// recorded goes to the store thread (the opener does not wait for the write), the kept bytes of
/// hits are let go and their real files are opened in the background. Runs on the opener's
/// worker.
pub fn settle() {
    give_slot();
    let opened = OPENED.with(|o| std::mem::take(&mut *o.borrow_mut()));
    for o in opened {
        match o {
            Opened::Recorded { dir, file, key, rec } => {
                rec.on.store(false, Ordering::Relaxed);
                let reads = std::mem::take(&mut *rec.reads.lock().unwrap_or_else(PoisonError::into_inner));
                if !rec.spoilt.load(Ordering::Relaxed) && !reads.is_empty() {
                    store_later(Store { dir, file, key, reads });
                }
            }
            Opened::Served(ix) => {
                *ix.kept.write().unwrap_or_else(PoisonError::into_inner) = None;
                warm(Arc::downgrade(&ix));
            }
        }
    }
}

/// One file's reads, to be written to the index.
struct Store {
    dir: PathBuf,
    file: PathBuf,
    key: String,
    reads: Vec<(u64, Vec<u8>)>,
}

/// Writes waiting for the store thread, and whether it runs.
static STORES: Mutex<(VecDeque<Store>, bool)> = Mutex::new((VecDeque::new(), false));
static STORES_WAKE: Condvar = Condvar::new();
/// Writes handed over and not done yet.
static STORING: AtomicU64 = AtomicU64::new(0);

/// Hands `s` to the store thread (started on first use; without a thread it is written here).
fn store_later(s: Store) {
    STORING.fetch_add(1, Ordering::SeqCst);
    let mut g = STORES.lock().unwrap_or_else(PoisonError::into_inner);
    if !g.1 {
        g.1 = std::thread::Builder::new().name("hyprcut-index-store".into()).spawn(storer).is_ok();
    }
    if g.1 {
        g.0.push_back(s);
        STORES_WAKE.notify_one();
    } else {
        drop(g);
        write(s);
    }
}

fn write(s: Store) {
    disk::store(&FORMAT, &s.dir, &s.file, &s.key, &Kept::of(s.reads).encode(), CAP);
    STORING.fetch_sub(1, Ordering::SeqCst);
}

fn storer() {
    loop {
        let next = {
            let mut g = STORES.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(s) = g.0.pop_front() {
                    break s;
                }
                g = STORES_WAKE.wait(g).unwrap_or_else(PoisonError::into_inner);
            }
        };
        write(next);
    }
}

/// Waits until every write handed over is done (tests).
#[cfg(test)]
fn stored() {
    while STORING.load(Ordering::SeqCst) > 0 {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Real files still to open behind hits.
static WARM: Mutex<(VecDeque<Weak<Indexed>>, usize)> = Mutex::new((VecDeque::new(), 0));
static WARM_WAKE: Condvar = Condvar::new();

/// Opens `ix`'s real file on a warm thread (a source the pool already let go of is skipped).
fn warm(ix: Weak<Indexed>) {
    let mut g = WARM.lock().unwrap_or_else(PoisonError::into_inner);
    g.0.push_back(ix);
    while g.1 < WARMERS {
        let i = g.1;
        if std::thread::Builder::new().name(format!("hyprcut-index-warm-{i}")).spawn(warmer).is_err() {
            break;
        }
        g.1 += 1;
    }
    WARM_WAKE.notify_one();
}

fn warmer() {
    loop {
        let next = {
            let mut g = WARM.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(w) = g.0.pop_front() {
                    break w;
                }
                g = WARM_WAKE.wait(g).unwrap_or_else(PoisonError::into_inner);
            }
        };
        if let Some(ix) = next.upgrade() {
            let _ = ix.real();
        }
    }
}

impl Services for Indexing {
    fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn read_file_bounded(&self, path: &str, max: u64) -> io::Result<Vec<u8>> {
        self.inner.read_file_bounded(path, max)
    }
    fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
        self.inner.write_file(path, data)
    }
    fn write_file_with(&self, path: &str, fill: &mut dyn FnMut(&mut dyn io::Write) -> io::Result<()>) -> io::Result<()> {
        self.inner.write_file_with(path, fill)
    }
    fn write_file_new(&self, path: &str, data: &[u8]) -> io::Result<()> {
        self.inner.write_file_new(path, data)
    }
    fn write_file_new_in_folder(&self, path: &str, data: &[u8]) -> io::Result<()> {
        self.inner.write_file_new_in_folder(path, data)
    }
    fn file_size(&self, path: &str) -> io::Result<u64> {
        self.inner.file_size(path)
    }
    fn file_stamp(&self, path: &str) -> io::Result<Option<filmcraft_project::FileStamp>> {
        self.inner.file_stamp(path)
    }
    fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        self.inner.read_range(path, offset, len)
    }
    fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        self.indexed_reader(path)
    }
    fn list_dir(&self, dir: &str) -> Option<io::Result<Vec<String>>> {
        self.inner.list_dir(dir)
    }
    fn file_loader(&self) -> Option<filmcraft_media::sequence::FrameLoader> {
        self.inner.file_loader()
    }
    fn export_in_memory(&self) -> bool {
        self.inner.export_in_memory()
    }
    fn file_entry(&self, path: &str) -> Option<io::Result<DirEntry>> {
        self.inner.file_entry(path)
    }
    fn list_entries(&self, dir: &str) -> Option<io::Result<Vec<DirEntry>>> {
        self.inner.list_entries(dir)
    }
    fn volumes(&self) -> Vec<Volume> {
        self.inner.volumes()
    }
    fn home_dir(&self) -> Option<String> {
        self.inner.home_dir()
    }
    fn documents_dir(&self) -> Option<String> {
        self.inner.documents_dir()
    }
}

/// The kept files in `dir` (tests).
#[cfg(test)]
fn kept_files(dir: &std::path::Path) -> Vec<PathBuf> {
    disk::files(&FORMAT, dir).into_iter().map(|f| f.0).collect()
}

#[cfg(test)]
#[path = "hyprcut_media_index_tests.rs"]
mod tests;
