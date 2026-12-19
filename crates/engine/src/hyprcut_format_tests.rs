//! Hyprcut fork: a `.tokigami` film behaves like a `.fcproj` one, through the command interface.

use serde_json::json;

use crate::Session;
use crate::hyprcut_save::{Kind, Outcome, on_worker, poll, wait};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("hc-format-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn opened(path: &str) -> Session {
    let mut s = Session::default();
    s.execute("file.open", json!({"path": path})).unwrap();
    s
}

fn path_in(d: &std::path::Path, name: &str) -> String {
    d.join(name).to_string_lossy().into_owned()
}

#[test]
fn a_tokigami_film_is_its_fcproj_written_lean_and_reopens_equal_to_it() {
    crate::hyprcut_format::set_test_lean(Some(true)); // HYPRCUT_LEAN_FILM=on
    let d = temp_dir("same");
    let mut s = demo();
    let (ours, stock) = (path_in(&d, "door.tokigami"), path_in(&d, "door.fcproj"));
    s.execute("file.saveCopy", json!({"path": ours})).unwrap();
    s.execute("file.saveCopy", json!({"path": stock})).unwrap();
    let (ours_bytes, stock_bytes) = (std::fs::read(&ours).unwrap(), std::fs::read(&stock).unwrap());
    assert!(!stock_bytes.contains(&b'\n'), "a .fcproj stays the encoder's one compact line");
    assert_eq!(ours_bytes, crate::hyprcut_format::written(true, &stock_bytes), "a .tokigami is exactly that film written lean");
    assert!(filmcraft_format::hyprcut_lean::is_lean(&ours_bytes), "under our own header");
    assert!(ours_bytes.len() < filmcraft_format::hyprcut_readable::layout(&stock_bytes).len(), "leaner than the film laid out");
    assert!(ours_bytes.iter().filter(|&&b| b == b'\n').count() > 100, "one value per line");
    assert_eq!(*opened(&ours).project, *opened(&stock).project);
    // with HYPRCUT_LEAN_FILM=off: what a .tokigami held before: FilmCraft's film laid out
    assert_eq!(crate::hyprcut_format::written(false, &stock_bytes), filmcraft_format::hyprcut_readable::layout(&stock_bytes));
    let _ = std::fs::remove_dir_all(&d);
}

/// Lines that differ between two texts: what a line diff shows as removed plus added.
fn changed_lines(a: &str, b: &str) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    // longest common subsequence of what is left
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut diag = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y { diag + 1 } else { up.max(row[j]) };
            diag = up;
        }
    }
    let common = row[b.len()];
    a.len() + b.len() - 2 * common
}

/// Clips in every sequence of the open film.
fn clips(s: &Session) -> usize {
    let tracks = |i: &filmcraft_project::ProjectItem| match &i.kind {
        filmcraft_project::ItemKind::Sequence(q) => q.video_tracks.iter().chain(&q.audio_tracks).map(|t| t.items.len()).sum(),
        _ => 0,
    };
    s.project.sequences().map(tracks).sum()
}

/// A razor cut adds a clip on each track it cuts: the clip's fields and its effects, one per line,
/// short values kept on their line (about 45 lines with the standard effects). Besides those, the
/// cut piece gets a new length and what pointed at it a new id: a handful of lines.
const LINES_PER_NEW_CLIP: usize = 60;

#[test]
fn one_razor_cut_changes_a_few_lines_of_a_tokigami_and_a_resave_changes_none() {
    let d = temp_dir("razor");
    let path = path_in(&d, "door.tokigami");
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();
    s.execute("file.save", json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before, "saving an unchanged film writes the same file");
    let had = clips(&s);
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
    let added = clips(&s) - had;
    assert!(added > 0, "the cut split a clip");
    s.execute("file.save", json!({})).unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    assert_ne!(after, before, "the cut is in the file");
    let changed = changed_lines(&before, &after);
    assert!(changed > 0 && changed < added * LINES_PER_NEW_CLIP, "a razor cut that added {added} clips changed {changed} lines");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_plain_save_keeps_each_film_on_its_own_path() {
    let d = temp_dir("plain");
    for name in ["door.fcproj", "door.tokigami"] {
        let path = path_in(&d, name);
        let mut s = demo();
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        let r = on_worker(|| s.execute("file.save", json!({}))).unwrap();
        assert_eq!(r["saving"], true, "{name} goes to the save worker: {r}");
        wait(&mut s);
        assert!(matches!(&poll(&mut s)[..], [Outcome::Saved { kind: Kind::Save, .. }]), "{name}");
        assert_eq!(s.path.as_deref(), Some(path.as_str()), "{name} keeps its path");
        assert_eq!(*opened(&path).project, *s.project, "{name} holds the edit");
    }
    let mut files: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    // each film, and the version its save replaced (RE-12)
    assert_eq!(files, ["door.fcproj", "door.fcproj~1", "door.tokigami", "door.tokigami~1"], "no file was renamed or added");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_worker_save_lays_a_tokigami_out_and_leaves_an_fcproj_compact() {
    // the window hands the worker compact bytes; the layout happens there, off the window's thread
    let d = temp_dir("worker-layout");
    for name in ["door.tokigami", "door.fcproj"] {
        let path = path_in(&d, name);
        let mut s = demo();
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        assert_eq!(on_worker(|| s.execute("file.save", json!({}))).unwrap()["saving"], true);
        wait(&mut s);
        let _ = poll(&mut s);
        let on_disk = std::fs::read(&path).unwrap();
        let stored = crate::doc_path::project_for_document(&s.project, Some(&path), |p| s.media.follow(p));
        let compact = filmcraft_format::encode_with_view(&stored, Some(&s.project_view()), false);
        if name.ends_with(".tokigami") {
            assert!(on_disk.iter().filter(|&&b| b == b'\n').count() > 100, "laid out one value per line");
            assert_eq!(*opened(&path).project, *s.project, "and it holds the edit");
        } else {
            assert_eq!(on_disk, compact, "an .fcproj is the encoder's compact line, byte for byte");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_tokigami_film_is_remembered_and_imports_as_a_film() {
    let d = temp_dir("recent");
    let path = path_in(&d, "door.tokigami");
    demo().execute("file.saveCopy", json!({"path": path})).unwrap();
    let s = opened(&path);
    assert_eq!(s.prefs.general.recent_projects.first(), Some(&path), "it leads the recent list");
    let mut other = Session::default();
    let before = other.project.sequences().count();
    other.execute("file.import", json!({"paths": [path]})).unwrap();
    assert!(other.project.sequences().count() > before, "its sequences merge in, as a film's do");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_crashed_tokigami_film_recovers_onto_its_own_path() {
    let d = temp_dir("recover");
    let path = path_in(&d, "door.tokigami");
    let start = |s: &mut Session| {
        let mut cfg = crate::autosave::AutosaveConfig::new(&d);
        cfg.journal_debounce = std::time::Duration::from_millis(20);
        s.start_autosave(cfg).unwrap();
    };
    let mut a = demo();
    start(&mut a);
    a.execute("file.saveAs", json!({"path": path})).unwrap();
    a.execute("sequence.addEdit", json!({"seconds": 1.5})).unwrap();
    let t0 = std::time::Instant::now();
    while {
        a.poll_persistence();
        a.persistence.as_ref().unwrap().status.journaled_revision != a.revision
    } {
        assert!(t0.elapsed() < std::time::Duration::from_secs(10), "the journal never caught up");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let edited = (*a.project).clone();
    let journal = a.persistence.as_ref().unwrap().session_dir.join("lock");
    a.persistence.take().unwrap().simulate_crash();
    // A real crash ends the process and every handle on its journal lock with it. Here the
    // "crashed" session lives on in this test process, and a child process another test thread
    // forks while the lock is open holds a copy of it until that child execs: for a moment the
    // lock still looks taken, and the journal looks like a live session's (seen in cargo test runs
    // of the whole crate, about half of them). Wait until the lock is free, as after a real crash.
    let t0 = std::time::Instant::now();
    while std::fs::File::options().read(true).write(true).open(&journal).is_ok_and(|f| f.try_lock().is_err()) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(10), "the crashed session's lock was never let go");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut b = Session::default();
    start(&mut b);
    assert_eq!(b.recovery_candidates().len(), 1);
    b.execute("file.recover", json!({})).unwrap();
    assert_eq!(*b.project, edited);
    assert_eq!(b.path.as_deref(), Some(path.as_str()), "it stays a .tokigami");
    b.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}
