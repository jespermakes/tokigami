// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Waveform peaks kept on disk (Jesper Makes fork, 18 Dec 2026), so a film's second open shows
//! its waveforms at once instead of decoding all its sound again (minutes cold for a long film on a network drive).
//!
//! One file a source and stream in `<data dir>/peaks/`, the data dir of the session (so
//! `--data-dir` gives a lab or a bench run its own cache). The timeline's peak job
//! (`panels/timeline/waveforms.rs`, `PeakCache::request`) runs its scan through [`through`]: a
//! hit hands back the stored list, a miss decodes and stores what the decode made. Only a whole
//! waveform is stored, never a retry's prefix or a failure. A nested sequence's mix is not
//! cached (its sound is the project's, not a file's).
//!
//! **Rule 7.** Everything that touches a drive happens in [`through`], which runs inside the
//! worker job. [`Disk::of`] runs on the UI thread and only reads the session and joins paths.
//!
//! **The key** is the audio file's path, its size and modification time (a stat in the worker,
//! before and after the decode, so a file written during the scan stores nothing), the duration
//! the scan covers, the stream and the peak resolution. The plan was to key on the item's
//! `last_read` record and stat nothing, but Jesper's films (converted from Premiere and Kdenlive)
//! carry no `last_read`: door short and the cabin copy have 0 of them, so that key would never
//! hit. The full key text is stored in the file and compared on read, so a hash collision is a
//! miss, never another file's waveform.
//!
//! **The file** (the format and folder upkeep are shared with the thumbnail cache, in
//! `hyprcut_disk_cache.rs`): magic, format version, key, peak count, a checksum of the peaks, the
//! peaks (little-endian `f32` pairs). Anything short, long, foreign or damaged is a miss, never a panic.
//! Writes go through the engine's atomic write (temp file, fsync, rename). A hit touches the
//! file's time, and when the folder grows past [`CAP`] the least recently used files go first.
//! A failed write (a full disk, a read-only folder) is silent: the waveform still shows, it is
//! just decoded again next time.
//!
//! `HYPRCUT_PEAKS_CACHE=off` turns it off for an A/B run; with the skin off it is off too.

use std::path::{Path, PathBuf};

use crate::hyprcut_disk_cache as disk;
#[cfg(test)]
use crate::hyprcut_disk_cache::{HEAD, touch};

/// The folder inside the data dir.
const FOLDER: &str = "peaks";
/// The file format: a file of another version is a miss. The payload is the peaks as
/// little-endian `f32` pairs, so a unit is 8 bytes.
const FORMAT: disk::Format = disk::Format { magic: b"TKGPEAKS", version: 1, ext: "peaks", unit: 8, max_units: MAX_PEAKS };
/// The resolution of the peaks the scan makes (one min/max pair per 256 samples at 48 kHz). A
/// scan of another resolution must change this, so old files miss.
const RESOLUTION: &str = "256@48000";
/// The most the folder holds before the least recently used files are removed (about 90 hours of
/// sound at the scan's resolution).
const CAP: u64 = 512 << 20;
/// Most peaks a file may claim: the scan's own limit (`waveforms.rs` `MAX_PEAKS`).
const MAX_PEAKS: u64 = 1 << 24;

/// Where one scan's peaks live on disk, worked out on the UI thread without touching a drive.
pub(crate) struct Disk {
    dir: PathBuf,
    audio: String,
    duration: i64,
    stream: usize,
}

impl Disk {
    /// The cache place for stream `stream` of the file `audio` (the file supplying a clip's sound),
    /// a scan `duration` ticks long. `None` with the skin off, with `HYPRCUT_PEAKS_CACHE=off`,
    /// without a data dir, or when `audio` is no file (a generator).
    pub(crate) fn of(app: &crate::FilmcraftApp, audio: &str, duration: i64, stream: usize) -> Option<Disk> {
        if !crate::hyprcut::enabled() || switched_off() {
            return None;
        }
        let data = app.session.persistence.as_ref()?.data_dir.clone();
        Disk::at(data, audio, duration, stream)
    }

    /// [`Disk::of`] for the data dir `data`.
    fn at(data: PathBuf, audio: &str, duration: i64, stream: usize) -> Option<Disk> {
        if !Path::new(audio).is_absolute() {
            return None;
        }
        Some(Disk { dir: data.join(FOLDER), audio: audio.to_owned(), duration, stream })
    }

    /// The key text for the file as it is now (`None` when it cannot be stat'ed).
    fn key(&self) -> Option<String> {
        let stamp = disk::stamp(&self.audio)?;
        Some(format!("tokigami peaks\naudio={}\n{stamp}\nduration={}\nstream={}\nresolution={RESOLUTION}\n", self.audio, self.duration, self.stream))
    }
}

/// Whether `HYPRCUT_PEAKS_CACHE=off` is set (read once).
fn switched_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("HYPRCUT_PEAKS_CACHE").is_ok_and(|v| v == "off"))
}

/// Runs a peak scan through the disk cache, in the worker job. `decode` is the scan; `made` takes
/// its whole waveform out of its result (`Err` gives back any other result: a retry, a failure),
/// and `hit` turns a stored waveform into a result. Without a `disk`, it is just `decode`.
pub(crate) fn through<R>(
    disk: Option<Disk>,
    decode: impl FnOnce() -> R,
    made: impl FnOnce(R) -> Result<Vec<(f32, f32)>, R>,
    hit: impl FnOnce(Vec<(f32, f32)>) -> R,
) -> R {
    let Some(disk) = disk else { return decode() };
    let Some(key) = disk.key() else { return decode() };
    let path = file_for(&disk.dir, &key);
    if let Some(list) = load(&path, &key) {
        disk::touch(&path);
        return hit(list);
    }
    match made(decode()) {
        Ok(list) => {
            // a file written while it was scanned: the peaks may be of neither version
            if disk.key().as_ref() == Some(&key) {
                store(&disk.dir, &path, &key, &list, CAP);
            }
            hit(list)
        }
        Err(other) => other,
    }
}

/// The cache file of `key` in `dir`.
fn file_for(dir: &Path, key: &str) -> PathBuf {
    disk::file_for(&FORMAT, dir, key)
}

/// The file's bytes for `key` and `list`.
#[cfg(test)]
fn encode(key: &str, list: &[(f32, f32)]) -> Vec<u8> {
    disk::encode(&FORMAT, key, &payload(list))
}

/// The peaks as the file holds them.
fn payload(list: &[(f32, f32)]) -> Vec<u8> {
    let mut peaks = Vec::with_capacity(list.len() * 8);
    for (lo, hi) in list {
        peaks.extend_from_slice(&lo.to_le_bytes());
        peaks.extend_from_slice(&hi.to_le_bytes());
    }
    peaks
}

/// The peaks of a payload that passed the checks.
fn peaks_of(payload: &[u8]) -> Vec<(f32, f32)> {
    let (pairs, _) = payload.as_chunks::<8>();
    pairs.iter().map(|&[a, b, c, d, e, f, g, h]| (f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h]))).collect()
}

/// The peaks in `bytes` if they are a whole cache file for `key`; `None` for anything else.
#[cfg(test)]
fn decode_file(bytes: &[u8], key: &str) -> Option<Vec<(f32, f32)>> {
    disk::decode(&FORMAT, bytes, key).map(peaks_of)
}

/// The stored peaks at `path` for `key`; any trouble is a miss.
fn load(path: &Path, key: &str) -> Option<Vec<(f32, f32)>> {
    disk::load(&FORMAT, path, key).map(|p| peaks_of(&p))
}

/// Writes `list` for `key` to `path` in `dir`, then keeps the folder under `cap`.
fn store(dir: &Path, path: &Path, key: &str, list: &[(f32, f32)], cap: u64) {
    disk::store(&FORMAT, dir, path, key, &payload(list), cap);
}

#[cfg(test)]
fn files(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    disk::files(&FORMAT, dir)
}

#[cfg(test)]
fn evict(dir: &Path, keep: u64) -> u64 {
    disk::evict(&FORMAT, dir, keep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn audio_file(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_str().unwrap().to_owned()
    }

    fn disk(data: &Path, audio: &str) -> Option<Disk> {
        Disk::at(data.to_path_buf(), audio, 1000, 0)
    }

    /// A waveform as a scan makes it: different values, so a mix-up shows.
    fn scanned(n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|i| (-(i as f32) / n as f32, (i as f32 * 0.37).sin().abs())).collect()
    }

    type Outcome = Result<Vec<(f32, f32)>, &'static str>;

    fn run(disk: Option<Disk>, decode: impl FnOnce() -> Outcome) -> Outcome {
        through(disk, decode, |r| r.map_err(Err), Ok)
    }

    #[test]
    fn a_hit_gives_what_the_decode_made_without_decoding() {
        let tmp = tempfile::tempdir().unwrap();
        let audio = audio_file(tmp.path(), "vo.wav", b"some sound");
        let decoded = run(disk(tmp.path(), &audio), || Ok(scanned(5000))).unwrap();
        let again = run(disk(tmp.path(), &audio), || panic!("a cached waveform was decoded again")).unwrap();
        assert_eq!(again, decoded);
        assert!(run(disk(tmp.path(), &audio).map(|d| Disk { stream: 1, ..d }), || Err("decoded")).is_err(), "another stream is a miss");
    }

    #[test]
    fn a_changed_file_is_a_miss() {
        let tmp = tempfile::tempdir().unwrap();
        let audio = audio_file(tmp.path(), "vo.wav", b"some sound");
        run(disk(tmp.path(), &audio), || Ok(scanned(100))).unwrap();
        // the same size, a new time: written over in place
        let f = std::fs::OpenOptions::new().write(true).open(&audio).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert_eq!(run(disk(tmp.path(), &audio), || Err("decoded")), Err("decoded"));
        std::fs::write(&audio, b"other sound, longer").unwrap();
        assert_eq!(run(disk(tmp.path(), &audio), || Err("decoded")), Err("decoded"));
    }

    #[test]
    fn a_retry_or_failure_is_never_stored() {
        let tmp = tempfile::tempdir().unwrap();
        let audio = audio_file(tmp.path(), "vo.wav", b"some sound");
        assert_eq!(run(disk(tmp.path(), &audio), || Err("retry")), Err("retry"));
        assert!(files(&tmp.path().join(FOLDER)).is_empty());
        assert_eq!(run(disk(tmp.path(), &audio), || Err("decoded")), Err("decoded"));
    }

    #[test]
    fn a_truncated_or_damaged_file_is_a_miss() {
        let tmp = tempfile::tempdir().unwrap();
        let audio = audio_file(tmp.path(), "vo.wav", b"some sound");
        run(disk(tmp.path(), &audio), || Ok(scanned(300))).unwrap();
        let stored = files(&tmp.path().join(FOLDER));
        assert_eq!(stored.len(), 1);
        let path = &stored[0].0;
        let whole = std::fs::read(path).unwrap();
        std::fs::write(path, &whole[..whole.len() - 3]).unwrap();
        assert_eq!(run(disk(tmp.path(), &audio), || Err("decoded")), Err("decoded"), "short");
        let mut flipped = whole.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 0x40;
        std::fs::write(path, &flipped).unwrap();
        assert_eq!(run(disk(tmp.path(), &audio), || Err("decoded")), Err("decoded"), "one bit flipped in the peaks");
        std::fs::write(path, &whole).unwrap();
        assert!(run(disk(tmp.path(), &audio), || Err("decoded")).is_ok(), "the whole file still hits");
    }

    #[test]
    fn junk_files_are_misses_and_never_panic() {
        let key = "tokigami peaks\naudio=/a\n";
        let good = encode(key, &scanned(40));
        assert!(decode_file(&good, key).is_some());
        assert!(decode_file(&good, "another key").is_none());
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut junk = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    seed as u8
                })
                .collect()
        };
        for n in [0, 1, 7, 8, 15, 16, 17, 40, 200, 4096] {
            assert!(decode_file(&junk(n), key).is_none());
        }
        for cut in 0..good.len() {
            assert!(decode_file(&good[..cut], key).is_none(), "cut at {cut}");
        }
        // a header that claims more peaks or a longer key than it has
        let mut lying = good.clone();
        lying[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_file(&lying, key).is_none());
        let at = HEAD + key.len();
        let mut lying = good.clone();
        lying[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode_file(&lying, key).is_none());
        let mut extra = good;
        extra.push(0);
        assert!(decode_file(&extra, key).is_none(), "trailing bytes");
    }

    #[test]
    fn eviction_keeps_the_most_recently_used() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(FOLDER);
        let now = SystemTime::now();
        let mut paths = Vec::new();
        for i in 0..6u64 {
            let key = format!("key {i}");
            let path = file_for(&dir, &key);
            store(&dir, &path, &key, &scanned(100), u64::MAX);
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(now - Duration::from_secs(100 - i)).unwrap();
            paths.push(path);
        }
        // the oldest is used again
        touch(&paths[0]);
        let one = files(&dir)[0].1;
        let left = evict(&dir, one * 3);
        assert!(left <= one * 3);
        let kept: Vec<bool> = paths.iter().map(|p| p.exists()).collect();
        assert_eq!(kept, [true, false, false, false, true, true], "the newest stay, the oldest unused go");
    }

    #[test]
    fn no_data_dir_place_for_a_generator() {
        assert!(Disk::at(PathBuf::from("/data"), "generator:Tone", 1, 0).is_none());
        assert!(Disk::at(PathBuf::from("/data"), "/media/films/vo.wav", 1, 0).is_some());
    }
}
