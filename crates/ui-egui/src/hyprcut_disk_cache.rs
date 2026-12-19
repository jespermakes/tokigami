// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The file format and the folder upkeep the disk caches share (Jesper Makes fork, 18 Dec 2026):
//! waveform peaks (`hyprcut_peaks_cache.rs`) and timeline thumbnails (`hyprcut_thumbs_cache.rs`).
//!
//! **A cache file**: an 8-byte magic, the format's version, the key text's length and the key
//! text, a count of payload units, an FNV-1a checksum of the payload, the payload. The whole key
//! text is compared on read, so a hash collision in the file name is a miss, never another
//! file's data. Anything short, long, foreign or damaged is a miss, never a panic.
//!
//! **The folder**: one file a key, named by the key's hash. A write goes to a temp file that is
//! renamed over the old one, with no fsync: a cache file can always be made again, and a file torn
//! by a power cut fails its checksum and is a miss (SP-05, 19 Dec 2026). A hit touches the file's
//! time, and when the folder grows past its cap the least recently used files go until 90 % is
//! left. A failed write (a full disk, a read-only folder) is silent: the cache is only a shortcut.
//! The lock guards only the folder's byte count; scans, writes and evictions run outside it.
//!
//! Every function here touches the drive: call them only from a worker (rule 7).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use filmcraft_engine::Services;

/// One cache's file format.
pub(crate) struct Format {
    /// What its files start with.
    pub magic: &'static [u8; 8],
    /// A file of another version is a miss.
    pub version: u32,
    /// The file name's extension (also how the folder's files are told from others).
    pub ext: &'static str,
    /// Bytes in one payload unit (the count in the header counts these).
    pub unit: u64,
    /// The most units a file may claim.
    pub max_units: u64,
}

/// Longest key text a file may claim.
pub(crate) const MAX_KEY: usize = 16 << 10;
/// Bytes before the key: magic, version, key length.
pub(crate) const HEAD: usize = 8 + 4 + 4;

/// FNV-1a, 64 bits: a hash that is the same in every build, for file names and the checksum.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The cache file of `key` in `dir`.
pub(crate) fn file_for(fmt: &Format, dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{:016x}.{}", fnv(key.as_bytes()), fmt.ext))
}

/// The file's bytes for `key` and `payload` (whole units).
pub(crate) fn encode(fmt: &Format, key: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD + key.len() + 16 + payload.len());
    out.extend_from_slice(fmt.magic);
    out.extend_from_slice(&fmt.version.to_le_bytes());
    out.extend_from_slice(&u32::try_from(key.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&(payload.len() as u64 / fmt.unit.max(1)).to_le_bytes());
    out.extend_from_slice(&fnv(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Takes `n` bytes off the front of `rest`.
fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if rest.len() < n {
        return None;
    }
    let (head, tail) = rest.split_at(n);
    *rest = tail;
    Some(head)
}

fn u32_of(rest: &mut &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(take(rest, 4)?.try_into().ok()?))
}

fn u64_of(rest: &mut &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(take(rest, 8)?.try_into().ok()?))
}

/// The payload in `bytes` if they are a whole cache file of `fmt` for `key`; `None` for
/// anything else.
pub(crate) fn decode<'a>(fmt: &Format, bytes: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let mut rest = bytes;
    if take(&mut rest, fmt.magic.len())? != fmt.magic || u32_of(&mut rest)? != fmt.version {
        return None;
    }
    let key_len = usize::try_from(u32_of(&mut rest)?).ok()?;
    if key_len > MAX_KEY || take(&mut rest, key_len)? != key.as_bytes() {
        return None;
    }
    let count = u64_of(&mut rest)?;
    let sum = u64_of(&mut rest)?;
    if count > fmt.max_units || Some(rest.len() as u64) != count.checked_mul(fmt.unit) || fnv(rest) != sum {
        return None;
    }
    Some(rest)
}

/// The payload stored at `path` for `key`; any trouble is a miss.
pub(crate) fn load(fmt: &Format, path: &Path, key: &str) -> Option<Vec<u8>> {
    let most = (HEAD + MAX_KEY + 16) as u64 + fmt.max_units.saturating_mul(fmt.unit);
    let bytes = filmcraft_engine::FsServices.read_file_bounded(path.to_str()?, most).ok()?;
    decode(fmt, &bytes, key).map(<[u8]>::to_vec)
}

/// Marks `path` as just used, so eviction keeps it. The time is set through a read handle: the
/// file is never opened for writing on a hit.
pub(crate) fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// What one cache folder holds, as far as this process knows.
#[derive(Default)]
struct Held {
    /// Bytes in the folder (summed once, then kept up to date by the writes): eviction looks at
    /// the folder only when this passes the cap.
    bytes: u64,
    /// A store is evicting this folder now; others only count.
    evicting: bool,
}

/// Each cache folder's [`Held`]. Held only to add and compare, never across a drive call.
static HELD: Mutex<Option<HashMap<PathBuf, Held>>> = Mutex::new(None);

fn held<R>(f: impl FnOnce(&mut HashMap<PathBuf, Held>) -> R) -> R {
    let mut g = HELD.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// Writes `bytes` to `path` through a temp file beside it and a rename, so a reader sees the old
/// file or the new, never half of one. No fsync: see the module note.
fn write_plain(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let tmp = PathBuf::from(tmp);
    let written = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Writes `payload` for `key` to `path` in `dir`, then keeps the folder under `cap`. Failures are
/// silent.
pub(crate) fn store(fmt: &Format, dir: &Path, path: &Path, key: &str, payload: &[u8], cap: u64) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let bytes = encode(fmt, key, payload);
    // the file this one replaces leaves the count
    let replaced = std::fs::metadata(path).map_or(0, |m| m.len());
    if write_plain(path, &bytes).is_err() {
        return;
    }
    let known = held(|h| {
        h.get_mut(dir).map(|e| {
            e.bytes = e.bytes.saturating_sub(replaced).saturating_add(bytes.len() as u64);
            e.bytes
        })
    });
    let total = match known {
        Some(total) => total,
        None => {
            // first write to this folder in this run: sum it once, the new file included
            let summed: u64 = files(fmt, dir).iter().map(|f| f.1).sum();
            held(|h| h.entry(dir.to_path_buf()).or_insert(Held { bytes: summed, evicting: false }).bytes)
        }
    };
    if total <= cap || !held(|h| h.get_mut(dir).is_some_and(|e| !std::mem::replace(&mut e.evicting, true))) {
        return;
    }
    let left = evict(fmt, dir, cap - cap / 10);
    held(|h| {
        if let Some(e) = h.get_mut(dir) {
            e.bytes = left;
            e.evicting = false;
        }
    });
}

/// The bytes this process counts in `dir` (tests).
#[cfg(test)]
pub(crate) fn held_bytes(dir: &Path) -> Option<u64> {
    held(|h| h.get(dir).map(|e| e.bytes))
}

/// The cache files in `dir`: path, size, time of last use.
pub(crate) fn files(fmt: &Format, dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == fmt.ext))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| (e.path(), meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        })
        .collect()
}

/// Removes the least recently used cache files in `dir` until it holds at most `keep` bytes;
/// returns what it holds after.
pub(crate) fn evict(fmt: &Format, dir: &Path, keep: u64) -> u64 {
    let mut all = files(fmt, dir);
    all.sort_by_key(|f| std::cmp::Reverse(f.2));
    let mut total = 0u64;
    for (path, len, _) in all {
        if total.saturating_add(len) <= keep {
            total += len;
        } else if std::fs::remove_file(&path).is_err() {
            total = total.saturating_add(len);
        }
    }
    total
}

/// The stamp of the file at `path` as key text (`size=…`, `modified=…`), or `None` when it is no
/// file or cannot be stat'ed. One stat: the drive is asked.
pub(crate) fn stamp(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let stamp = filmcraft_project::FileStamp::new(meta.len(), meta.modified().ok()?);
    Some(format!("size={}\nmodified={}", stamp.size, stamp.modified))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FMT: Format = Format { magic: b"TKGTEST1", version: 1, ext: "tst", unit: 1, max_units: 1 << 20 };

    fn on_disk(dir: &Path) -> u64 {
        files(&FMT, dir).iter().map(|f| f.1).sum()
    }

    #[test]
    fn hyprcut_disk_cache_counts_each_file_once() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let dir = tmp.path().join("cache");
        let a = file_for(&FMT, &dir, "a");
        store(&FMT, &dir, &a, "a", &[1; 100], u64::MAX);
        assert_eq!(held_bytes(&dir), Some(on_disk(&dir)), "a new folder's first file is counted once");
        store(&FMT, &dir, &a, "a", &[2; 300], u64::MAX);
        assert_eq!(held_bytes(&dir), Some(on_disk(&dir)), "a replaced file leaves the count");
        let b = file_for(&FMT, &dir, "b");
        store(&FMT, &dir, &b, "b", &[3; 50], u64::MAX);
        assert_eq!(held_bytes(&dir), Some(on_disk(&dir)));
        assert_eq!(load(&FMT, &a, "a").as_deref(), Some(&[2u8; 300][..]), "the new payload is read back");
        let stray = std::fs::read_dir(&dir).expect("dir").flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tmp")).count();
        assert_eq!(stray, 0, "no temp file is left behind");
    }

    #[test]
    fn hyprcut_disk_cache_evicts_past_the_cap() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let dir = tmp.path().join("cache");
        for i in 0..20 {
            let key = format!("k{i}");
            store(&FMT, &dir, &file_for(&FMT, &dir, &key), &key, &[0; 1000], 10_000);
        }
        assert!(on_disk(&dir) <= 10_000, "the folder stays under its cap");
        assert_eq!(held_bytes(&dir), Some(on_disk(&dir)));
    }

    /// 1000 thumbnail-sized files through the engine's atomic write (two fsyncs) and through
    /// [`write_plain`] (SP-05). `cargo test -p filmcraft-ui-egui --release --lib
    /// hyprcut_disk_cache_bench -- --ignored --nocapture`.
    #[test]
    #[ignore = "a micro-bench, not a check"]
    fn hyprcut_disk_cache_bench() {
        use filmcraft_engine::Services;
        let tmp = tempfile::tempdir().expect("temp dir");
        let bytes = vec![7u8; 160 * 90 * 4];
        for name in ["atomic", "plain"] {
            let dir = tmp.path().join(name);
            std::fs::create_dir_all(&dir).expect("dir");
            let t = std::time::Instant::now();
            for i in 0..1000 {
                let path = dir.join(format!("{i}.thumb"));
                if name == "atomic" {
                    filmcraft_engine::FsServices.write_file(path.to_str().expect("utf8"), &bytes).expect("write");
                } else {
                    write_plain(&path, &bytes).expect("write");
                }
            }
            println!("hyprcut_disk_cache_bench {name}: {:.0} ms for 1000 files", t.elapsed().as_secs_f64() * 1e3);
        }
    }
}
