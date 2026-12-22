// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: nothing replaces or overwrites his work unseen (improvement spec RE-02 to RE-04,
//! our design notes on lost work, 18 Dec 2026).

use super::*;
use serde_json::json;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tk-lost-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start(s: &mut Session, data: &std::path::Path) {
    let mut cfg = autosave::AutosaveConfig::new(data);
    cfg.journal_debounce = std::time::Duration::from_secs(60);
    s.start_autosave(cfg).unwrap();
}

/// RE-02: recovering another session over a film with unsaved edits keeps those edits as an
/// auto-save version, as opening a film or starting a new one does.
#[test]
fn recovery_over_a_dirty_film_keeps_a_copy() {
    let d = temp_dir("recover-dirty");
    let old_dir = autosave::recovery_root(&d).join("1-1");
    std::fs::create_dir_all(&old_dir).unwrap();
    std::fs::write(old_dir.join("snapshot.fcproj"), filmcraft_format::encode(&filmcraft_project::Project::default(), false)).unwrap();

    let mut s = Session::default();
    start(&mut s, &d);
    s.execute("file.openDemoProject", json!({})).unwrap();
    let film = d.join("film A.fcproj").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": film})).unwrap();
    s.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    assert!(s.is_dirty());
    let edited = (*s.project).clone();

    let result = s.execute("file.recover", json!({"id": "1-1"})).unwrap();
    let snapshot = result["snapshot"].as_str().expect("the replaced film's unsaved edits are kept");
    let kept = filmcraft_format::decode(&std::fs::read(snapshot).unwrap()).unwrap().project;
    assert_eq!(kept.sequences().count(), edited.sequences().count());
    assert_ne!(*s.project, edited, "the recovered film is the one open now");
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// The demo film saved at `dir/name`, and a different valid film's bytes, as a command line run
/// (another process) would write them over it.
fn film_and_outside_edit(dir: &std::path::Path, name: &str) -> (Session, String, Vec<u8>) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let path = dir.join(name).to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let mut theirs = (*s.project).clone();
    theirs.name = "edited from the command line".into();
    (s, path, filmcraft_format::encode(&theirs, false))
}

/// RE-04: the editor saving over a film another process changed refuses, and the change stays.
#[test]
fn a_save_over_a_film_changed_on_disk_refuses_and_the_change_survives() {
    let d = temp_dir("changed-sync");
    let (mut s, path, theirs) = film_and_outside_edit(&d, "film.fcproj");
    std::fs::write(&path, &theirs).unwrap();
    s.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    let e = s.execute("file.save", json!({})).unwrap_err().to_string();
    assert!(e.contains(crate::hyprcut_disk::CHANGED), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), theirs, "the outside change is still there");
    assert!(s.is_dirty(), "and the open film is still unsaved");
    // Keep Mine: the next save goes over it
    crate::hyprcut_disk::forget(&path);
    s.execute("file.save", json!({})).unwrap();
    assert_ne!(std::fs::read(&path).unwrap(), theirs);
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-04: the window's save on the worker refuses the same way, and says so in its outcome.
#[test]
fn a_worker_save_over_a_changed_film_fails_with_the_reason() {
    let d = temp_dir("changed-worker");
    let (mut s, path, theirs) = film_and_outside_edit(&d, "film.fcproj");
    s.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    std::fs::write(&path, &theirs).unwrap();
    crate::hyprcut_save::on_worker(|| s.execute("file.save", json!({}))).unwrap();
    crate::hyprcut_save::wait(&mut s);
    let done = crate::hyprcut_save::poll(&mut s);
    assert!(matches!(&done[..], [crate::hyprcut_save::Outcome::Failed { error, .. }] if error.contains(crate::hyprcut_disk::CHANGED)), "{done:?}");
    assert_eq!(std::fs::read(&path).unwrap(), theirs);
    // opening the file again takes what is there now, and a save after that goes through
    s.execute("file.open", json!({"path": path, "force": true})).unwrap();
    s.execute("sequence.addEdit", json!({"seconds": 2.5})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// RE-04: a save waits while a command line run holds the film's lock file.
#[cfg(unix)]
#[test]
fn a_save_waits_for_the_command_lines_lock() {
    let d = temp_dir("cli-lock");
    let (mut s, path, _) = film_and_outside_edit(&d, "film.fcproj");
    s.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    let lock =
        std::fs::File::options().create(true).truncate(false).read(true).write(true).open(crate::hyprcut_disk::lock_path(std::path::Path::new(&path))).unwrap();
    lock.lock().unwrap();
    let t0 = std::time::Instant::now();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(lock);
    });
    s.execute("file.save", json!({})).unwrap();
    assert!(t0.elapsed() >= std::time::Duration::from_millis(250), "the save waited for the lock");
    release.join().unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// A WAV of one sample at `path`.
fn one_sample_wav(path: &std::path::Path) {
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

/// RE-01, the import's CPU job: the files of one import come into the film in one edit, so a
/// big import copies the film once and not once per file (706 files made 706 copies).
#[test]
fn an_import_of_many_files_changes_the_film_as_often_as_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<String> = (0..6)
        .map(|i| {
            let p = dir.path().join(format!("f{i}.wav"));
            one_sample_wav(&p);
            p.to_str().unwrap().to_string()
        })
        .collect();
    let edits = |paths: &[String]| {
        let mut s = Session::default();
        let before = s.revision;
        let r = s.execute("file.import", json!({"paths": paths})).unwrap();
        assert_eq!(r["items"].as_array().map(Vec::len), Some(paths.len()), "{r}");
        assert!(r["items"].as_array().unwrap().iter().all(|i| i.as_u64().is_some_and(|i| i > 0)), "each file has its item in the answer: {r}");
        s.revision - before
    };
    assert_eq!(edits(&paths), edits(&paths[..1]));
}
