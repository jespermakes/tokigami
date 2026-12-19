// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Timeline thumbnails kept on disk (Jesper Makes fork, 18 Dec 2026), so a film's second open
//! shows its thumbnails at once instead of opening and decoding every clip again.
//!
//! One file a picture in `<data dir>/thumbs/`, the data dir of the session (so `--data-dir` gives
//! a lab or a bench run its own cache). The frame server's job runs a thumbnail through
//! [`through`] (the hook is in `frames.rs`, `run_job`): a hit hands back the stored picture
//! without opening the media at all, a miss renders and stores what the render made. Only
//! background jobs of a media clip are cached (timeline, Project panel and Media Browser tiles),
//! never a monitor's frame, a sequence, a subclip, a generator, an image sequence, camera raw or a
//! clip with a proxy (what those show depends on more than the one file).
//!
//! **Rule 7.** Everything that touches a drive happens in [`through`], which runs on a frame
//! worker. [`know`] runs on the UI thread and only copies the session's data dir.
//!
//! **The key** is the media file's path, its size and modification time (a stat in the worker,
//! before the lookup and again after the render, so a file written meanwhile stores nothing), a
//! hash of what the clip's pictures depend on of the clip (its media, info and interpretation,
//! `MediaClip::content`, the same the engine keys its own frame caches on), the media time, the
//! width asked for and the build's version. The full key text is in the file and compared on
//! read, so a hash collision is a miss, never another clip's picture.
//!
//! **The file** is the shared format of `hyprcut_disk_cache.rs` (magic `TKGTHUMB`), the payload
//! the picture's width and height and its RGBA bytes as the frame server keeps them. About 58 kB
//! for a 160 pixel wide 16:9 tile. Past [`CAP`] the least recently used files go first.
//!
//! `HYPRCUT_THUMBS_CACHE=off` turns it off for an A/B run; with the skin off it is off too.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use filmcraft_project::{ItemId, ItemKind, MediaRef, Project};
use filmcraft_time::Tick;

use crate::frames::{FrameKey, Rgba, Target};
use crate::hyprcut_disk_cache as disk;

/// The folder inside the data dir.
const FOLDER: &str = "thumbs";
/// Widest and tallest picture stored (a tile is 160 wide; the Project panel's are larger).
const MAX_SIDE: u32 = 2048;
/// The file format: a file of another version is a miss. The payload is bytes.
const FORMAT: disk::Format = disk::Format { magic: b"TKGTHUMB", version: 1, ext: "thumb", unit: 1, max_units: 8 + 4 * (MAX_SIDE as u64) * (MAX_SIDE as u64) };
/// The most the folder holds before the least recently used files are removed (about 9000 tiles).
const CAP: u64 = 512 << 20;

/// The session's data dir, as the UI thread last saw it ([`know`]).
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Notes the session's data dir for the frame workers (UI thread, no drive call): called where a
/// thumbnail is asked for (`app/textures.rs`, `thumbnail_in`).
pub(crate) fn know(app: &crate::FilmcraftApp) {
    let data = app.session.persistence.as_ref().map(|p| &p.data_dir);
    let mut dir = DIR.lock().unwrap_or_else(|e| e.into_inner());
    if dir.as_ref() != data {
        *dir = data.cloned();
    }
}

/// Whether `HYPRCUT_THUMBS_CACHE=off` is set (read once).
fn switched_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("HYPRCUT_THUMBS_CACHE").is_ok_and(|v| v == "off"))
}

/// Where one thumbnail lives on disk: worked out from the project in memory, no drive call.
struct Place {
    dir: PathBuf,
    file: String,
    rest: String,
}

impl Place {
    /// The place of `item`'s picture at media time `time`, `width` pixels wide, in the data dir
    /// `data`. `None` for anything whose picture depends on more than one file and the clip.
    fn at(data: &Path, project: &Project, item: ItemId, time: Tick, width: u32) -> Option<Place> {
        let ItemKind::Media(m) = &project.item(item)?.kind else { return None };
        let MediaRef::File { path } = &m.media else { return None };
        if !Path::new(path).is_absolute()
            || m.offline
            || m.proxy.is_some()
            || width == 0
            || width > MAX_SIDE
            || m.info.video.is_none()
            || matches!(m.info.kind, filmcraft_media::MediaKind::ImageSequence)
            || filmcraft_media::still::dng::is_camera_raw(&m.info)
        {
            return None;
        }
        let content = disk::fnv(&serde_json::to_vec(&m.content()).ok()?);
        let rest = format!("content={content:016x}\ntime={}\nwidth={width}\nbuild={}\n", time.0, env!("CARGO_PKG_VERSION"));
        Some(Place { dir: data.join(FOLDER), file: path.clone(), rest })
    }

    /// The key text for the file as it is now (`None` when it cannot be stat'ed).
    fn key(&self) -> Option<String> {
        let stamp = disk::stamp(&self.file)?;
        Some(format!("tokigami thumb\nfile={}\n{stamp}\n{}", self.file, self.rest))
    }
}

/// Runs a frame job's render through the disk cache, on the frame worker. Only a background job
/// of a media clip is cached; anything else is just `render`.
pub(crate) fn through(
    project: &Project,
    key: FrameKey,
    time: Tick,
    background: bool,
    cancel: &AtomicBool,
    render: impl FnOnce() -> Option<(Rgba, bool)>,
) -> Option<(Rgba, bool)> {
    let place = || {
        if !background || key.draft || !crate::hyprcut::enabled() || switched_off() {
            return None;
        }
        let Target::Item(item) = key.target else { return None };
        let data = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        Place::at(&data, project, item, time, key.size)
    };
    run(place(), || cancel.load(Ordering::Relaxed) || filmcraft_media::pending::is_set(), render)
}

/// [`through`] for a worked out place: `unfinished` says, after the render, whether its result is
/// incomplete (cancelled, or its data still loading) and must not be stored.
fn run(place: Option<Place>, unfinished: impl FnOnce() -> bool, render: impl FnOnce() -> Option<(Rgba, bool)>) -> Option<(Rgba, bool)> {
    let Some(place) = place else { return render() };
    let Some(key) = place.key() else { return render() };
    let path = disk::file_for(&FORMAT, &place.dir, &key);
    if let Some(img) = disk::load(&FORMAT, &path, &key).and_then(|p| picture_of(&p)) {
        disk::touch(&path);
        return Some((img, false));
    }
    let made = render();
    // a render preview, the 1x1 stand-in of a failed render, or an unfinished job: not stored
    if let Some((img, false)) = &made
        && img.w * img.h > 1
        && !unfinished()
        && place.key().as_ref() == Some(&key)
        && let Some(payload) = payload(img)
    {
        disk::store(&FORMAT, &place.dir, &path, &key, &payload, CAP);
    }
    made
}

/// The picture as the file holds it: width, height (little-endian `u32`), the RGBA bytes.
fn payload(img: &Rgba) -> Option<Vec<u8>> {
    let (w, h) = (u32::try_from(img.w).ok()?, u32::try_from(img.h).ok()?);
    if w > MAX_SIDE || h > MAX_SIDE || img.px.len() != img.w * img.h * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(8 + img.px.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&img.px);
    Some(out)
}

/// The picture of a payload that passed the checks, if its sizes agree with its bytes.
fn picture_of(payload: &[u8]) -> Option<Rgba> {
    let (head, px) = payload.split_at_checked(8)?;
    let (w, h) = head.split_at(4);
    let (w, h) = (u32::from_le_bytes(w.try_into().ok()?), u32::from_le_bytes(h.try_into().ok()?));
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || px.len() as u64 != u64::from(w) * u64::from(h) * 4 {
        return None;
    }
    Some(Rgba { w: w as usize, h: h as usize, px: px.to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::{Duration, SystemTime};

    fn media_file(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_str().unwrap().to_owned()
    }

    /// A project with one movie clip of the file `path`.
    fn project_with(path: &str) -> (Project, ItemId) {
        use filmcraft_media::MediaSource;
        let mut p = Project::new("Thumbs");
        let g = filmcraft_media::generators::GeneratorSource::new(
            filmcraft_media::Generator::ColorMatte { color: [0.9, 0.2, 0.1, 1.0] },
            1920,
            1080,
            filmcraft_time::FrameRate::FPS_24,
            Tick(10 * filmcraft_time::TICKS_PER_SECOND),
        );
        let mut info = g.info().clone();
        info.kind = filmcraft_media::MediaKind::Movie;
        let clip = filmcraft_project::MediaClip {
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
        let id = p.add_item("clip", filmcraft_project::Label::Iris, ItemKind::Media(Box::new(clip)), None);
        (p, id)
    }

    fn place(data: &Path, p: &Project, id: ItemId, at: i64) -> Option<Place> {
        Place::at(data, p, id, Tick(at), 160)
    }

    /// A picture as a render makes it: different bytes, so a mix-up shows.
    fn rendered(w: usize, h: usize, seed: u8) -> Rgba {
        Rgba { w, h, px: (0..w * h * 4).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect() }
    }

    fn same(a: &Option<(Rgba, bool)>, b: &Option<(Rgba, bool)>) -> bool {
        match (a, b) {
            (Some((x, px)), Some((y, py))) => x.w == y.w && x.h == y.h && x.px == y.px && px == py,
            (None, None) => true,
            _ => false,
        }
    }

    fn miss(place: Option<Place>) -> bool {
        let rendered_again = Cell::new(false);
        run(
            place,
            || false,
            || {
                rendered_again.set(true);
                Some((rendered(4, 3, 9), false))
            },
        );
        rendered_again.get()
    }

    fn stored(data: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
        disk::files(&FORMAT, &data.join(FOLDER))
    }

    #[test]
    fn a_hit_gives_what_a_fresh_render_made_without_rendering() {
        let tmp = tempfile::tempdir().unwrap();
        let file = media_file(tmp.path(), "a.mp4", b"some pictures");
        let (p, id) = project_with(&file);
        let fresh = run(place(tmp.path(), &p, id, 1000), || false, || Some((rendered(160, 90, 1), false)));
        let again = run(place(tmp.path(), &p, id, 1000), || false, || panic!("a cached thumbnail was rendered again"));
        assert!(same(&again, &fresh));
        assert!(miss(place(tmp.path(), &p, id, 2000)), "another media time is a miss");
        assert!(miss(Place::at(tmp.path(), &p, id, Tick(1000), 320)), "another width is a miss");
    }

    #[test]
    fn a_changed_file_or_clip_is_a_miss() {
        let tmp = tempfile::tempdir().unwrap();
        let file = media_file(tmp.path(), "a.mp4", b"some pictures");
        let (mut p, id) = project_with(&file);
        run(place(tmp.path(), &p, id, 0), || false, || Some((rendered(160, 90, 1), false)));
        assert!(!miss(place(tmp.path(), &p, id, 0)));
        // the same size, a new time: written over in place
        let f = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert!(miss(place(tmp.path(), &p, id, 0)));
        std::fs::write(&file, b"other pictures, longer").unwrap();
        assert!(miss(place(tmp.path(), &p, id, 0)));
        // the clip interpreted another way shows another picture
        assert!(!miss(place(tmp.path(), &p, id, 0)));
        if let Some(ItemKind::Media(m)) = p.items.get_mut(&id).map(|i| &mut i.kind) {
            m.interpret.color_space = Some(filmcraft_color::ColorSpace::Rec2100Pq);
        }
        assert!(miss(place(tmp.path(), &p, id, 0)));
    }

    #[test]
    fn an_unfinished_or_failed_render_is_never_stored() {
        let tmp = tempfile::tempdir().unwrap();
        let file = media_file(tmp.path(), "a.mp4", b"some pictures");
        let (p, id) = project_with(&file);
        run(place(tmp.path(), &p, id, 0), || true, || Some((rendered(160, 90, 1), false)));
        run(place(tmp.path(), &p, id, 0), || false, || Some((rendered(1, 1, 1), false)));
        run(place(tmp.path(), &p, id, 0), || false, || Some((rendered(160, 90, 1), true)));
        run(place(tmp.path(), &p, id, 0), || false, || None);
        assert!(stored(tmp.path()).is_empty());
    }

    #[test]
    fn a_truncated_or_damaged_file_is_a_miss() {
        let tmp = tempfile::tempdir().unwrap();
        let file = media_file(tmp.path(), "a.mp4", b"some pictures");
        let (p, id) = project_with(&file);
        run(place(tmp.path(), &p, id, 0), || false, || Some((rendered(160, 90, 1), false)));
        let files = stored(tmp.path());
        assert_eq!(files.len(), 1);
        let path = &files[0].0;
        let whole = std::fs::read(path).unwrap();
        std::fs::write(path, &whole[..whole.len() - 5]).unwrap();
        assert!(miss(place(tmp.path(), &p, id, 0)), "short");
        let mut flipped = whole.clone();
        let mid = flipped.len() - 1000;
        flipped[mid] ^= 0x10;
        std::fs::write(path, &flipped).unwrap();
        assert!(miss(place(tmp.path(), &p, id, 0)), "one bit flipped in the picture");
        std::fs::write(path, &whole).unwrap();
        assert!(!miss(place(tmp.path(), &p, id, 0)), "the whole file still hits");
    }

    #[test]
    fn hostile_bytes_never_panic() {
        let key = "tokigami thumb\nfile=/a\n";
        let good = disk::encode(&FORMAT, key, &payload(&rendered(16, 9, 3)).unwrap());
        assert!(disk::decode(&FORMAT, &good, key).and_then(picture_of).is_some());
        let mut seed = 0x2545_f491_4f6c_dd1du64;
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
        for n in [0, 1, 7, 8, 9, 16, 17, 40, 600, 4096] {
            let j = junk(n);
            assert!(disk::decode(&FORMAT, &j, key).and_then(picture_of).is_none());
            let _ = picture_of(&j); // a payload of junk is a miss or a picture, never a panic
        }
        for cut in 0..good.len() {
            assert!(disk::decode(&FORMAT, &good[..cut], key).is_none(), "cut at {cut}");
        }
        // a header that claims a longer key or more bytes than it has
        let mut lying = good.clone();
        lying[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(disk::decode(&FORMAT, &lying, key).is_none());
        let at = disk::HEAD + key.len();
        let mut lying = good.clone();
        lying[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(disk::decode(&FORMAT, &lying, key).is_none());
        // a payload whose sizes disagree with its bytes, with a good checksum
        for (w, h) in [(0u32, 9u32), (16, 0), (17, 9), (u32::MAX, u32::MAX), (MAX_SIDE + 1, 1)] {
            let mut p = payload(&rendered(16, 9, 3)).unwrap();
            p[..4].copy_from_slice(&w.to_le_bytes());
            p[4..8].copy_from_slice(&h.to_le_bytes());
            let file = disk::encode(&FORMAT, key, &p);
            assert!(disk::decode(&FORMAT, &file, key).and_then(picture_of).is_none(), "{w}x{h}");
        }
    }

    #[test]
    fn eviction_keeps_the_most_recently_used() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(FOLDER);
        let now = SystemTime::now();
        let one = payload(&rendered(16, 9, 0)).unwrap();
        let mut paths = Vec::new();
        for i in 0..6u64 {
            let key = format!("key {i}");
            let path = disk::file_for(&FORMAT, &dir, &key);
            disk::store(&FORMAT, &dir, &path, &key, &one, u64::MAX);
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(now - Duration::from_secs(100 - i)).unwrap();
            paths.push(path);
        }
        disk::touch(&paths[0]); // the oldest is used again
        let size = disk::files(&FORMAT, &dir)[0].1;
        assert!(disk::evict(&FORMAT, &dir, size * 3) <= size * 3);
        let kept: Vec<bool> = paths.iter().map(|p| p.exists()).collect();
        assert_eq!(kept, [true, false, false, false, true, true], "the newest stay, the oldest unused go");
    }

    #[test]
    fn only_a_plain_media_file_gets_a_place() {
        let tmp = tempfile::tempdir().unwrap();
        let (p, id) = project_with("/media/films/a.mp4");
        assert!(place(tmp.path(), &p, id, 0).is_some());
        let (mut q, id) = project_with("relative/a.mp4");
        assert!(place(tmp.path(), &q, id, 0).is_none(), "no absolute file");
        let (p, id) = project_with("/media/films/a.mp4");
        assert!(Place::at(tmp.path(), &p, id, Tick(0), MAX_SIDE + 1).is_none(), "too wide");
        let (mut r, id2) = project_with("/media/films/b.mp4");
        if let Some(ItemKind::Media(m)) = r.items.get_mut(&id2).map(|i| &mut i.kind) {
            m.proxy = Some(MediaRef::File { path: "/media/proxies/b.mov".into() });
        }
        assert!(place(tmp.path(), &r, id2, 0).is_none(), "a proxy may stand in");
        let seq = q.new_sequence("Seq", filmcraft_project::SequenceSettings::default(), 1, 1, None);
        assert!(place(tmp.path(), &q, seq, 0).is_none(), "a sequence");
    }
}
