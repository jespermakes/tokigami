// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the save and open batch of the improvement spec (RE-10 to RE-13, SP-01, SP-07,
//! our design notes on the save path, 19 Dec 2026).

use super::*;
use serde_json::json;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tk-savepath-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let t0 = std::time::Instant::now();
    while !f() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn start(s: &mut Session, data: &std::path::Path) {
    let mut cfg = autosave::AutosaveConfig::new(data);
    cfg.journal_debounce = std::time::Duration::from_millis(20);
    s.start_autosave(cfg).unwrap();
}

fn journaled(s: &mut Session) -> u64 {
    s.poll_persistence();
    s.persistence.as_ref().unwrap().status.journaled_revision
}

/// Side files on for this thread (in `data`) until dropped.
struct SideFiles;
impl SideFiles {
    fn on(data: &std::path::Path) -> SideFiles {
        hyprcut_view::set_test_dir(Some(data.to_path_buf()));
        SideFiles
    }
}
impl Drop for SideFiles {
    fn drop(&mut self) {
        hyprcut_view::set_test_dir(None);
    }
}

/// RE-11: a film recovered after a crash comes back at the view it was saved with (playhead,
/// tabs), not at zero, so the next Ctrl+S does not write a reset view over the side file.
#[test]
fn a_recovered_film_gets_its_view_back() {
    let d = temp_dir("recover-view");
    let views = d.join("views");
    let _side = SideFiles::on(&views);
    let film = d.join("door.tokigami").to_string_lossy().to_string();
    let mut a = Session::default();
    start(&mut a, &d);
    a.execute("file.openDemoProject", json!({})).unwrap();
    a.execute("playhead.set", json!({"seconds": 4})).unwrap();
    a.execute("file.saveAs", json!({"path": film})).unwrap();
    let (playhead, tabs) = (a.playhead(), a.state.open_sequences.clone());
    assert_ne!(playhead, Session::default().playhead());
    a.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    let rev = a.revision;
    wait_for("journal", || journaled(&mut a) == rev);
    a.persistence.take().unwrap().simulate_crash();

    let mut c = Session::default();
    start(&mut c, &d);
    c.execute("file.recover", json!({})).unwrap();
    assert_eq!(c.path.as_deref(), Some(film.as_str()));
    assert_eq!(c.playhead(), playhead, "the playhead comes back from the side file");
    assert_eq!(c.state.open_sequences, tabs, "and the tabs");
    c.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// The demo film saved at `dir/name`, clean.
fn saved_film(dir: &std::path::Path, name: &str) -> (Session, String) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let path = dir.join(name).to_string_lossy().into_owned();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    assert!(!s.is_dirty());
    (s, path)
}

fn edit(s: &mut Session) {
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
}

/// RE-12: each save keeps the version it replaces next to the film, as `film.tokigami~1`, from
/// the window's worker and from a save that writes at once.
#[test]
fn a_save_keeps_the_previous_version_next_to_the_film() {
    let d = temp_dir("prev");
    for (name, worker) in [("door.tokigami", false), ("cabin.fcproj", true)] {
        let (mut s, path) = saved_film(&d, name);
        let first = std::fs::read(&path).unwrap();
        edit(&mut s);
        if worker {
            hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
            hyprcut_save::wait(&mut s);
        } else {
            s.execute("file.save", json!({})).unwrap();
        }
        assert!(!s.is_dirty());
        let prev = format!("{path}~1");
        assert_eq!(std::fs::read(&prev).unwrap(), first, "{name}: the version before the save is kept");
        assert_ne!(std::fs::read(&path).unwrap(), first);
        // one generation: the next save moves it on
        let second = std::fs::read(&path).unwrap();
        edit(&mut s);
        s.execute("file.save", json!({})).unwrap();
        assert_eq!(std::fs::read(&prev).unwrap(), second, "{name}: one generation");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-12: the first save of a film upgraded from an older schema keeps the original first; when
/// the original cannot be read for that backup, the save is refused and the original stays.
#[cfg(unix)]
#[test]
fn a_migration_save_without_its_backup_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp_dir("migrate");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/tests/fixtures/v1-edit.fcproj");
    let path = d.join("old.fcproj");
    std::fs::copy(&fixture, &path).unwrap();
    let p = path.to_string_lossy().to_string();
    let mut s = Session::default();
    s.execute("file.open", json!({"path": p})).unwrap();
    edit(&mut s);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = s.execute("file.save", json!({}));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(r.is_err(), "no backup, no save: {r:?}");
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(&fixture).unwrap(), "the original stays");
    assert!(s.is_dirty());
    // readable again: the backup is made and the save goes ahead
    let r = s.execute("file.save", json!({})).unwrap();
    assert!(r["backup"].as_str().is_some_and(|b| b.ends_with("old (schema v1 backup).fcproj")), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// The machine's own files, with every film write slowed down and the thread that made it
/// recorded: a cold network drive, for the races of RE-10 and the threads of SP-01.
struct SlowDrive {
    ms: u64,
    writers: std::sync::Mutex<Vec<(String, String)>>,
    /// Each `file_size` asked: the path and the thread that asked.
    sized: std::sync::Mutex<Vec<(String, String)>>,
}

impl SlowDrive {
    fn new(ms: u64) -> std::sync::Arc<SlowDrive> {
        std::sync::Arc::new(SlowDrive { ms, writers: Default::default(), sized: Default::default() })
    }
    /// The threads that wrote `path`.
    fn writers_of(&self, path: &str) -> Vec<String> {
        self.writers.lock().unwrap().iter().filter(|(p, _)| p == path).map(|(_, t)| t.clone()).collect()
    }
}

impl Services for SlowDrive {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        FsServices.read_file(path)
    }
    fn read_file_bounded(&self, path: &str, max: u64) -> std::io::Result<Vec<u8>> {
        FsServices.read_file_bounded(path, max)
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        let me = std::thread::current().name().unwrap_or("?").to_string();
        self.writers.lock().unwrap().push((path.to_string(), me));
        std::thread::sleep(std::time::Duration::from_millis(self.ms));
        FsServices.write_file(path, data)
    }
    fn file_size(&self, path: &str) -> std::io::Result<u64> {
        let me = std::thread::current().name().unwrap_or("?").to_string();
        self.sized.lock().unwrap().push((path.to_string(), me));
        FsServices.file_size(path)
    }
    fn list_dir(&self, path: &str) -> Option<std::io::Result<Vec<String>>> {
        FsServices.list_dir(path)
    }
    fn write_file_new_in_folder(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.write_file(path, data)
    }
}

/// The demo film saved at `dir/name` on a slow drive, clean.
fn slow_film(dir: &std::path::Path, name: &str, ms: u64) -> (Session, String, std::sync::Arc<SlowDrive>) {
    let (mut s, path) = saved_film(dir, name);
    let drive = SlowDrive::new(ms);
    s.services = drive.clone();
    (s, path, drive)
}

/// SP-01: a save that waits for its answer (the control channel, an agent, the save prompt
/// before) is written by the save worker all the same: the calling thread never writes the film.
#[test]
fn a_save_that_waits_is_written_by_the_worker() {
    let d = temp_dir("waits");
    let (mut s, path, drive) = slow_film(&d, "door.tokigami", 1);
    edit(&mut s);
    let r = s.execute("file.save", json!({})).unwrap();
    assert!(r.get("saving").is_none(), "it answers once written: {r}");
    assert!(!s.is_dirty());
    let writers = drive.writers_of(&path);
    assert_eq!(writers, ["hyprcut-save"], "written on the worker, not the calling thread");
    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!(*t.project, *s.project);
    let _ = std::fs::remove_dir_all(&d);
}

/// A control call's save holds its answer, not the frame (`hyprcut_save::held`): it answers at once
/// with its job while an earlier write runs, its answer comes once its own write landed, and a
/// window Save asked meanwhile queues behind it instead of replacing it.
#[test]
fn a_held_save_answers_once_written_and_is_never_replaced() {
    let d = temp_dir("held");
    let (mut s, path, drive) = slow_film(&d, "door.tokigami", 150);
    edit(&mut s);
    hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap(); // a window save writing
    edit(&mut s);
    let r = hyprcut_save::held(|| s.execute("file.save", json!({}))).unwrap();
    let job = r["held"].as_u64().unwrap_or_else(|| panic!("a held answer: {r}"));
    assert!(hyprcut_save::take_held(job).is_none(), "not written yet");
    let held = s.project.clone();
    s.execute("sequence.addEdit", json!({"seconds": 2.0})).unwrap();
    hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap(); // queued behind it
    hyprcut_save::wait(&mut s);
    let answer = hyprcut_save::take_held(job).expect("its write landed").unwrap();
    assert_eq!(answer["path"], json!(path));
    assert!(hyprcut_save::take_held(job).is_none(), "given once");
    assert_eq!(drive.writers_of(&path).len(), 3, "every save wrote: none replaced the held one");
    assert_ne!(*reopened(&path).project, *held, "the newer window save landed after it");
    let _ = std::fs::remove_dir_all(&d);
}

/// Save a FilmCraft Copy with no path keeps a copy already there, and the worker asks the drive
/// whether one is: the calling thread (the UI thread) asks nothing about the copy's file.
#[test]
fn a_filmcraft_copy_asks_on_the_worker_whether_one_is_there() {
    let d = temp_dir("fccopy");
    let (mut s, path, drive) = slow_film(&d, "door.tokigami", 1);
    let copy = crate::hyprcut_filmcraft_copy::default_path(&path);
    let me = std::thread::current().name().unwrap_or("?").to_string();
    let asked_here = || drive.sized.lock().unwrap().iter().filter(|(p, t)| *p == copy && *t == me).count();
    s.execute(crate::hyprcut_filmcraft_copy::ID, json!({})).unwrap();
    assert!(std::path::Path::new(&copy).is_file());
    let first = std::fs::read(&copy).unwrap();
    edit(&mut s);
    let e = s.execute(crate::hyprcut_filmcraft_copy::ID, json!({})).unwrap_err().to_string();
    assert!(e.contains("already exists"), "{e}");
    assert_eq!(std::fs::read(&copy).unwrap(), first, "the copy there was kept");
    assert_eq!(asked_here(), 0, "the calling thread asked nothing about the copy");
    s.execute(crate::hyprcut_filmcraft_copy::ID, json!({"replace": true})).unwrap();
    assert_ne!(std::fs::read(&copy).unwrap(), first, "replace writes over it");
    let _ = std::fs::remove_dir_all(&d);
}

/// SP-01: the window's save hands over the project, not a copy of it: an edit made while the slow
/// write runs is not in the file, and the film the worker wrote is the one asked for.
#[test]
fn the_window_save_hands_over_the_film_as_it_was() {
    let d = temp_dir("handover");
    let (mut s, path, _drive) = slow_film(&d, "door.tokigami", 150);
    edit(&mut s);
    let asked = s.project.clone();
    let r = hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
    assert_eq!(r["saving"], true, "{r}");
    assert!(std::sync::Arc::ptr_eq(&asked, &s.project), "no copy was made on the window's thread");
    edit(&mut s); // while the worker writes
    hyprcut_save::wait(&mut s);
    assert!(s.is_dirty());
    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!(*t.project, *asked);
    let _ = std::fs::remove_dir_all(&d);
}

fn reopened(path: &str) -> Session {
    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    t
}

/// RE-10 (A3): a Save As runs slowly on the worker; a save that waits (the control channel)
/// asked meanwhile goes to the film's new file, where the film is going, not the old one.
#[test]
fn a_waiting_save_during_a_slow_save_as_goes_to_the_new_file() {
    let d = temp_dir("race-as");
    let (mut s, old, _drive) = slow_film(&d, "door.tokigami", 150);
    let before = std::fs::read(&old).unwrap();
    edit(&mut s);
    let new = d.join("moved.tokigami").to_string_lossy().into_owned();
    hyprcut_save::on_worker(|| s.execute("file.saveAs", json!({"path": new}))).unwrap();
    edit(&mut s);
    s.execute("file.save", json!({})).unwrap(); // engine.execute, while the Save As writes
    assert_eq!(s.path.as_deref(), Some(new.as_str()));
    assert!(!s.is_dirty());
    assert_eq!(*reopened(&new).project, *s.project, "the newest state is in the new file");
    assert_eq!(std::fs::read(&old).unwrap(), before, "the old file was not written over");
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-10: a window Save asked while a Save As runs goes where the film ends up: to the old file
/// when that Save As fails.
#[cfg(unix)]
#[test]
fn a_save_after_a_failed_save_as_stays_with_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp_dir("race-asfail");
    let (mut s, old, _drive) = slow_film(&d, "door.tokigami", 100);
    edit(&mut s);
    let locked = d.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let new = locked.join("moved.tokigami").to_string_lossy().into_owned();
    hyprcut_save::on_worker(|| s.execute("file.saveAs", json!({"path": new}))).unwrap();
    hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
    hyprcut_save::wait(&mut s);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let done = hyprcut_save::poll(&mut s);
    assert!(matches!(&done[..], [hyprcut_save::Outcome::Failed { .. }, hyprcut_save::Outcome::Saved { kind: hyprcut_save::Kind::Save, .. }]), "{done:?}");
    assert_eq!(s.path.as_deref(), Some(old.as_str()));
    assert!(!s.is_dirty(), "the edit is saved, in the old file");
    assert_eq!(*reopened(&old).project, *s.project);
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-10 (A-N4): Revert asked while a slow save writes goes back to that save, not the version
/// before it.
#[test]
fn revert_during_a_slow_save_goes_back_to_that_save() {
    let d = temp_dir("race-revert");
    let (mut s, _path, _drive) = slow_film(&d, "door.tokigami", 150);
    edit(&mut s);
    let saved = s.project.clone();
    hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
    edit(&mut s); // then thrown away
    s.execute("file.revert", json!({})).unwrap();
    assert_eq!(*s.project, *saved, "the revert opened the save that was under way");
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-10 (A-N5): Save a Copy over the open film's own file, or over the file it is moving to, is
/// refused; the film is untouched and stays unsaved.
#[test]
fn a_copy_over_the_open_film_is_refused() {
    let d = temp_dir("copy-self");
    let (mut s, path, _drive) = slow_film(&d, "door.tokigami", 100);
    let before = std::fs::read(&path).unwrap();
    edit(&mut s);
    let spelled = format!("{}/./door.tokigami", d.display());
    let e = s.execute("file.saveCopy", json!({"path": spelled})).unwrap_err().to_string();
    assert!(e.contains("open film"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let new = d.join("moved.tokigami").to_string_lossy().into_owned();
    hyprcut_save::on_worker(|| s.execute("file.saveAs", json!({"path": new}))).unwrap();
    assert!(s.execute("file.saveCopy", json!({"path": new})).is_err(), "nor over the file it is moving to");
    hyprcut_save::wait(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-10 (B9): the view is written after the film, bound to it: a Save As that fails leaves no
/// view for the file it never wrote.
#[cfg(unix)]
#[test]
fn a_failed_save_as_writes_no_view() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp_dir("view-after");
    let views = d.join("views");
    let _side = SideFiles::on(&views);
    let (mut s, path) = saved_film(&d, "door.tokigami");
    assert!(hyprcut_view::side_file(&views, &path).is_file(), "a save that landed keeps its view");
    let locked = d.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let new = locked.join("moved.tokigami").to_string_lossy().into_owned();
    let r = s.execute("file.saveAs", json!({"path": new}));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(r.is_err());
    assert!(!hyprcut_view::side_file(&views, &new).exists(), "no view for a film that was not written");
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-13 (A5): a recovery folder whose lock cannot be asked (an I/O error) is never deleted, even
/// when no snapshot shows in it.
#[cfg(unix)]
#[test]
fn a_recovery_folder_with_an_unclear_lock_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp_dir("unclear-lock");
    let dir = autosave::recovery_root(&d).join("1-1");
    std::fs::create_dir_all(&dir).unwrap();
    let lock = dir.join("lock");
    std::fs::write(&lock, b"").unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o000)).unwrap();
    let mut s = Session::default();
    start(&mut s, &d);
    let kept = dir.is_dir();
    s.shutdown();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(kept, "an unclear answer deletes nothing");
    // a clear stale answer still clears an empty folder
    let mut s = Session::default();
    start(&mut s, &d);
    s.shutdown();
    assert!(!dir.exists(), "a stale, empty folder goes");
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-13 (A6): a snapshot that does not match its session.json (a crash between the two writes)
/// is recovered without a film path, so no Save can put it over the wrong film.
#[test]
fn a_snapshot_its_meta_does_not_match_is_recovered_without_a_path() {
    let d = temp_dir("meta-mismatch");
    let film = d.join("door.tokigami").to_string_lossy().to_string();
    let mut a = Session::default();
    start(&mut a, &d);
    a.execute("file.openDemoProject", json!({})).unwrap();
    a.execute("file.saveAs", json!({"path": film})).unwrap();
    edit(&mut a);
    let rev = a.revision;
    wait_for("journal", || journaled(&mut a) == rev);
    let session_dir = a.persistence.as_ref().unwrap().session_dir.clone();
    a.persistence.take().unwrap().simulate_crash();
    // the next snapshot landed, its meta did not
    let mut other = (*a.project).clone();
    other.name = "written after the meta".into();
    std::fs::write(session_dir.join("snapshot.fcproj"), filmcraft_format::encode(&other, false)).unwrap();

    let mut c = Session::default();
    start(&mut c, &d);
    c.execute("file.recover", json!({})).unwrap();
    assert_eq!(c.project.name, other.name, "the snapshot is recovered");
    assert_eq!(c.path, None, "but not onto a film path its meta named for other bytes");
    c.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-13 (A-N6): `cut.fcproj` and `cut.tokigami` in one folder keep their own auto-save rings.
#[test]
fn two_films_of_one_stem_keep_their_own_auto_saves() {
    let d = temp_dir("same-stem");
    let mut s = Session::default();
    s.prefs.auto_save.max_versions = 1;
    for name in ["cut.fcproj", "cut.tokigami"] {
        s.execute("file.openDemoProject", json!({"force": true})).unwrap();
        s.execute("file.saveAs", json!({"path": d.join(name).to_string_lossy()})).unwrap();
        edit(&mut s);
        s.execute("file.newProject", json!({})).unwrap(); // keeps the unsaved edit as an auto-save version
    }
    let versions = std::fs::read_dir(d.join(filmcraft_format::autosave::AUTO_SAVE_DIR)).unwrap().count();
    assert_eq!(versions, 2, "one version per film: neither rotated the other's away");
    let _ = std::fs::remove_dir_all(&d);
}

/// SP-07: the window tells whether a film handed over is the open one by the path's words alone
/// (a cold drive is never asked from the UI thread): spellings of one path match, other files
/// and other folders do not, and a drive that is not there answers all the same.
#[test]
fn a_film_path_is_compared_by_its_words() {
    use hyprcut_save::same_path;
    assert!(same_path("/mnt/nowhere/films/door.tokigami", "/mnt/nowhere/films/./door.tokigami"));
    assert!(same_path("/mnt/nowhere/films/door.tokigami", "/mnt/nowhere//films/door.tokigami"));
    assert!(!same_path("/mnt/nowhere/films/door.tokigami", "/mnt/nowhere/films/door.fcproj"));
    assert!(!same_path("/mnt/nowhere/films/door.tokigami", "/mnt/elsewhere/films/door.tokigami"));
}
