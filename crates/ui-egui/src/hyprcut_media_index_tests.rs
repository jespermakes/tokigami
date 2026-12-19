// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The media index's tests: relations only (a hit is what a fresh open gives, a change is a miss,
//! junk is a miss and never a panic).

use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use filmcraft_engine::{FsServices, MediaPool};

/// The host's file services, counting how often a reader was opened and read.
#[derive(Default)]
struct Counting {
    opens: AtomicUsize,
    reads: Arc<AtomicUsize>,
}

struct CountedReader {
    inner: SharedReader,
    reads: Arc<AtomicUsize>,
}

impl ByteReader for CountedReader {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn modified(&self) -> Option<SystemTime> {
        self.inner.modified()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.inner.read_at(offset, buf)
    }
}

impl Services for Counting {
    fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
        FsServices.read_file(path)
    }
    fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
        FsServices.write_file(path, data)
    }
    fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        Some(FsServices.reader(path)?.map(|inner| Arc::new(CountedReader { inner, reads: self.reads.clone() }) as SharedReader))
    }
}

impl Counting {
    fn asked(&self) -> usize {
        self.opens.load(Ordering::Relaxed) + self.reads.load(Ordering::Relaxed)
    }
}

/// A WAV file of `secs` seconds of a tone at `hz`, 48 kHz mono 16-bit: our own bytes.
fn wav(secs: f32, hz: f32) -> Vec<u8> {
    let n = (48_000.0 * secs) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n * 2).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&96_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(n * 2).to_le_bytes());
    for i in 0..n {
        let v = ((i as f32 / 48_000.0 * hz * std::f32::consts::TAU).sin() * 8000.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

struct Lab {
    _tmp: tempfile::TempDir,
    media: String,
    dir: PathBuf,
    host: Arc<Counting>,
}

impl Lab {
    fn new(bytes: &[u8]) -> Lab {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let media = root.join("tone.wav").to_str().unwrap().to_string();
        std::fs::write(&media, bytes).unwrap();
        Lab { dir: root.join("data").join(FOLDER), _tmp: tmp, media, host: Arc::new(Counting::default()) }
    }

    fn services(&self) -> Indexing {
        Indexing::new(self.host.clone(), self.dir.clone())
    }

    /// The media facts of one open through the index, as the opener does it (open, then settle).
    fn open(&self) -> filmcraft_media::MediaInfo {
        let src = MediaPool::default().open_file(&self.media, &self.services()).unwrap();
        settle();
        stored();
        src.info().clone()
    }

    /// As [`Lab::open`], but the source is let go before the open settles, so the warm thread
    /// that follows a hit finds nothing to open: what is counted is the open alone.
    fn open_alone(&self) -> filmcraft_media::MediaInfo {
        let info = MediaPool::default().open_file(&self.media, &self.services()).unwrap().info().clone();
        settle();
        stored();
        info
    }

    /// The media facts of a fresh open with no index at all.
    fn fresh(&self) -> filmcraft_media::MediaInfo {
        MediaPool::default().open_file(&self.media, &FsServices).unwrap().info().clone()
    }

    /// Sets the media file's time `secs` from now.
    fn set_time(&self, secs: u64) {
        let f = std::fs::OpenOptions::new().write(true).open(&self.media).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(secs)).unwrap();
    }
}

#[test]
fn a_hit_gives_what_a_fresh_open_gives_without_asking_the_file() {
    let lab = Lab::new(&wav(0.5, 440.0));
    let first = lab.open_alone();
    assert_eq!(kept_files(&lab.dir).len(), 1, "the first open keeps its reads");
    let asked = lab.host.asked();
    assert!(asked > 0);
    let second = lab.open_alone();
    assert_eq!(second, first);
    assert_eq!(second, lab.fresh());
    assert_eq!(lab.host.asked(), asked, "a hit neither opens nor reads the file");
}

#[test]
fn a_hit_reads_the_real_file_past_the_kept_bytes() {
    let bytes = wav(2.0, 440.0); // longer than the 64 KiB the open reads, so its tail is not kept
    let lab = Lab::new(&bytes);
    lab.open();
    let r = lab.services().reader(&lab.media).unwrap().unwrap();
    settle();
    let mut tail = vec![0u8; 64];
    let at = bytes.len() as u64 - 64;
    r.read_at(at, &mut tail).unwrap();
    assert_eq!(tail, bytes[bytes.len() - 64..]);
}

#[test]
fn a_changed_file_is_a_miss() {
    let lab = Lab::new(&wav(0.5, 440.0));
    let before = lab.open();
    // the same size, a new time
    lab.set_time(60);
    let asked = lab.host.asked();
    assert_eq!(lab.open(), lab.fresh());
    assert!(lab.host.asked() > asked, "a new time is read anew");
    // new contents: another length
    std::fs::write(&lab.media, wav(1.5, 220.0)).unwrap();
    let opened = lab.open();
    assert_eq!(opened, lab.fresh());
    assert!(opened.duration > before.duration, "the longer file is seen as longer");
}

#[test]
fn a_file_changed_after_its_hit_is_never_read_as_the_old_one() {
    let bytes = wav(2.0, 440.0); // longer than the 64 KiB the open reads, so its tail is not kept
    let lab = Lab::new(&bytes);
    lab.open();
    // a hit, its open not settled yet, so no warm thread has opened the real file
    let r = lab.services().reader(&lab.media).unwrap().unwrap();
    // replaced before the real file was opened: same length, other bytes, a new time
    let other: Vec<u8> = bytes.iter().map(|b| b ^ 0x55).collect();
    let next = format!("{}.new", lab.media);
    std::fs::write(&next, &other).unwrap();
    std::fs::rename(&next, &lab.media).unwrap();
    lab.set_time(120);
    let mut buf = vec![0u8; 32];
    let at = bytes.len() as u64 - 32;
    assert!(r.read_at(at, &mut buf).is_err(), "bytes past the kept ones are refused, never the new file's");
    settle();
}

#[test]
fn a_corrupt_index_file_is_a_miss_and_never_a_panic() {
    let lab = Lab::new(&wav(0.05, 440.0));
    let good = lab.open();
    let file = kept_files(&lab.dir).pop().unwrap();
    let whole = std::fs::read(&file).unwrap();
    let mut junk: Vec<Vec<u8>> = (0..whole.len()).step_by(61).map(|n| whole[..n].to_vec()).collect();
    for bit in (0..whole.len() * 8).step_by(997) {
        let mut flipped = whole.clone();
        flipped[bit / 8] ^= 1 << (bit % 8);
        junk.push(flipped);
    }
    let mut seed = 0x1234_5678u64;
    for len in [0usize, 1, 16, 100, 4096] {
        junk.push(
            (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    (seed >> 33) as u8
                })
                .collect(),
        );
    }
    for bytes in junk {
        std::fs::write(&file, &bytes).unwrap();
        assert_eq!(lab.open(), good, "a damaged index never changes what the file says");
    }
}

#[test]
fn hostile_payloads_decode_to_nothing() {
    let range = |at: u64, n: u64, fill: usize| {
        let mut v = at.to_le_bytes().to_vec();
        v.extend_from_slice(&n.to_le_bytes());
        v.extend(std::iter::repeat_n(7u8, fill));
        v
    };
    let len = 1000;
    assert!(Kept::decode(&range(0, 10, 10), len).is_some(), "a sane payload decodes");
    for bad in [
        range(0, 0, 0),                                  // an empty range
        range(995, 10, 10),                              // past the end of the file
        range(u64::MAX - 2, 10, 10),                     // an offset that overflows
        range(0, u64::MAX, 4),                           // a length far over the bytes there
        range(0, 10, 9),                                 // short
        [range(0, 10, 10), range(5, 10, 10)].concat(),   // overlapping
        [range(100, 10, 10), range(0, 10, 10)].concat(), // out of order
        vec![1, 2, 3],                                   // a torn header
    ] {
        assert!(Kept::decode(&bad, len).is_none(), "{bad:?}");
    }
}

#[test]
fn every_read_kept_reads_back_the_same_bytes() {
    let file: Vec<u8> = (0..4000u32).map(|i| (i * 31 % 251) as u8).collect();
    let reads: Vec<(u64, usize)> = vec![(0, 12), (8, 40), (8, 4), (100, 16), (116, 4), (3000, 900), (2990, 20), (500, 1)];
    let kept = Kept::of(reads.iter().map(|&(at, n)| (at, file[at as usize..at as usize + n].to_vec())).collect());
    let again = Kept::decode(&kept.encode(), file.len() as u64).unwrap();
    assert_eq!(again, kept);
    for (at, n) in reads {
        let mut buf = vec![0u8; n];
        assert!(again.fill(at, &mut buf), "{at}+{n}");
        assert_eq!(buf, file[at as usize..at as usize + n]);
    }
    let mut gap = vec![0u8; 8];
    assert!(!again.fill(60, &mut gap), "bytes never read are not made up");
    assert!(!again.fill(3990, &mut [0u8; 20]), "nor past a kept range's end");
}
