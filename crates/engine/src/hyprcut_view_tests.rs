//! Hyprcut fork: a `.tokigami` keeps its view beside it, through the command interface.

use filmcraft_project::{ItemId, ProjectView, SequenceView};
use serde_json::json;

use super::{opened, read, set_test_dir, side_file, write};
use crate::Session;

struct Dirs {
    root: std::path::PathBuf,
}

impl Dirs {
    /// A film folder and a data folder; side files are on for this thread until dropped.
    fn new(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("hc-view-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("films")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        set_test_dir(Some(root.join("data")));
        Dirs { root }
    }
    fn film(&self, name: &str) -> String {
        self.root.join("films").join(name).to_string_lossy().into_owned()
    }
    fn data(&self) -> std::path::PathBuf {
        self.root.join("data")
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn opened_at(path: &str) -> Session {
    let mut s = Session::default();
    s.execute("file.open", json!({"path": path})).unwrap();
    s
}

fn zoomed(s: &mut Session, pps: f64) {
    let seq = s.state.active_sequence.unwrap();
    s.state.timeline_views.insert(seq, SequenceView { pps, scroll: 3.0, v_scroll: 0.0, a_scroll: 0.0, video_track_h: 60.0, audio_track_h: 40.0 });
}

fn has_view_inside(path: &str) -> bool {
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    doc.get("view").is_some_and(|v| !v.is_null())
}

#[test]
fn moving_the_playhead_and_zooming_leave_a_tokigami_film_unchanged_and_reopen_there() {
    let d = Dirs::new("playhead");
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(!has_view_inside(&path), "the view is not in the film");

    s.execute("playhead.set", json!({"seconds": 4})).unwrap();
    zoomed(&mut s, 333.0);
    s.execute("file.save", json!({})).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before, "a view change leaves the film's bytes as they were");

    let t = opened_at(&path);
    assert_eq!(t.playhead(), s.playhead(), "the playhead comes back from beside the film");
    assert_ne!(t.playhead(), Session::default().playhead(), "and it moved");
    assert_eq!(t.project_view().sequences, s.project_view().sequences, "the zoom too");
}

/// B9: a view change leaves the film clean, so a quit asks nothing; the side file still takes the
/// view he left, and the film reopens there. An unsaved film is left to the save prompt.
#[test]
fn a_clean_quit_keeps_the_view_and_an_unsaved_one_leaves_it_to_the_prompt() {
    let d = Dirs::new("quit");
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let before = std::fs::read(&path).unwrap();
    s.execute("playhead.set", json!({"seconds": 4})).unwrap();
    zoomed(&mut s, 333.0);
    assert!(!s.is_dirty(), "a view change is no edit");
    assert!(super::keep_at_quit(&s));
    assert!(!super::keep_at_quit(&s), "nothing moved since: not written again");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the film is untouched");
    let t = opened_at(&path);
    assert_eq!(t.playhead(), s.playhead(), "it reopens where he left it");
    assert_eq!(t.project_view().sequences, s.project_view().sequences);

    s.execute("playhead.set", json!({"seconds": 6})).unwrap();
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
    assert!(s.is_dirty());
    assert!(!super::keep_at_quit(&s), "unsaved: the prompt decides");
}

#[test]
fn an_fcproj_film_keeps_its_view_inside_as_stock() {
    let d = Dirs::new("fcproj");
    let path = d.film("door.fcproj");
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let before = std::fs::read(&path).unwrap();
    s.execute("playhead.set", json!({"seconds": 4})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    assert!(has_view_inside(&path));
    assert_ne!(std::fs::read(&path).unwrap(), before, "stock writes the playhead into the film");
    assert!(!d.data().join(super::FOLDER).exists(), "no side file for an .fcproj");
    let stored = crate::doc_path::project_for_document(&s.project, Some(&path), |p| s.media.follow(p));
    let stock = filmcraft_format::encode_with_view(&stored, Some(&s.project_view()), false);
    assert_eq!(std::fs::read(&path).unwrap(), stock, "byte for byte what the stock encoder writes");
}

#[test]
fn an_old_tokigami_with_its_view_inside_opens_at_that_view() {
    let d = Dirs::new("old");
    let path = d.film("old.tokigami");
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 6})).unwrap();
    zoomed(&mut s, 250.0);
    let view = s.project_view();
    std::fs::write(&path, filmcraft_format::encode_with_view(&s.project, Some(&view), false)).unwrap();
    // a side file from earlier says otherwise: the view inside is the newer one
    let mut stale = view.clone();
    stale.playheads.clear();
    write(&d.data(), &path, &stale).unwrap();

    let mut t = opened_at(&path);
    assert_eq!(t.playhead(), s.playhead(), "the playhead saved inside");
    assert_eq!(t.project_view().sequences, view.sequences, "the zoom saved inside");

    // its first save moves the view out of the film, and it still opens there
    t.execute("file.save", json!({})).unwrap();
    assert!(!has_view_inside(&path));
    assert_eq!(opened_at(&path).playhead(), s.playhead());
}

#[test]
fn a_missing_or_corrupt_side_file_opens_at_the_default_view() {
    let d = Dirs::new("corrupt");
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 5})).unwrap();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let side = side_file(&d.data(), &path);
    assert!(side.exists());
    let fresh = opened_at(&d.film("door.tokigami")).project_view();
    assert!(!fresh.playheads.is_empty(), "with its side file it opens where it was");

    std::fs::remove_file(&side).unwrap();
    let missing = opened_at(&path);
    assert!(missing.project_view().playheads.is_empty(), "missing: the default view");
    assert!(missing.state.active_sequence.is_some(), "on its first sequence");

    for junk in [&b"{not json"[..], b"", b"{\"format\":\"tokigami.view\",\"version\":99,\"film\":\"x\",\"view\":{}}", b"[1,2,3]"] {
        std::fs::write(&side, junk).unwrap();
        let t = opened_at(&path);
        assert!(t.project_view().playheads.is_empty(), "corrupt side file {:?}: the default view", String::from_utf8_lossy(junk));
        assert!(t.state.active_sequence.is_some());
    }
}

#[test]
fn a_side_file_is_for_one_film_only() {
    let d = Dirs::new("one");
    let (a, b) = (d.film("a.tokigami"), d.film("b.tokigami"));
    assert_ne!(side_file(&d.data(), &a), side_file(&d.data(), &b));
    let mut view = ProjectView::default();
    view.playheads.insert(ItemId(424_242), filmcraft_time::Tick(i64::MAX));
    write(&d.data(), &a, &view).unwrap();
    assert_eq!(read(&d.data(), &a), Some(view));
    assert_eq!(read(&d.data(), &b), None, "another film's view is not this one's");
    // a side file copied over another film's name holds the other path: refused
    std::fs::copy(side_file(&d.data(), &a), side_file(&d.data(), &b)).unwrap();
    assert_eq!(read(&d.data(), &b), None);
    // an id that is not a sequence of the film is dropped by the restore, as for a view inside
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": a})).unwrap();
    let mut t = Session::default();
    t.execute("file.open", json!({"path": a})).unwrap();
    assert!(!t.project_view().playheads.contains_key(&ItemId(424_242)));
}

#[test]
fn with_side_files_off_a_tokigami_is_stock() {
    let d = Dirs::new("off");
    set_test_dir(None);
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 4})).unwrap();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    assert!(has_view_inside(&path), "no data folder: the view stays in the film");
    assert!(opened(&mut Session::default(), &path, None).is_none());
}

#[test]
fn an_unwritable_data_folder_keeps_the_view_in_the_film() {
    let d = Dirs::new("unwritable");
    // a file where the side files' folder should be: the side file cannot be written
    std::fs::write(d.data().join(super::FOLDER), b"").unwrap();
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 4})).unwrap();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    assert!(has_view_inside(&path), "the view is never lost");
    assert_eq!(opened_at(&path).playhead(), s.playhead());
}

#[cfg(unix)]
#[test]
fn a_film_in_a_read_only_folder_still_opens_at_its_kept_view() {
    let d = Dirs::new("readonly");
    let path = d.film("door.tokigami");
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 3})).unwrap();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let folder = d.root.join("films");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let t = opened_at(&path);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(t.playhead(), s.playhead(), "nothing beside the film was needed");
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(files.len(), 1, "no file beside the film: {files:?}");
}

#[test]
fn a_headless_save_never_moves_or_drops_a_tokigami_view() {
    let d = Dirs::new("headless");
    let path = d.film("door.tokigami");
    // an old .tokigami with its view inside, saved headless (no window data folder)
    let mut s = demo();
    s.execute("playhead.set", json!({"seconds": 6})).unwrap();
    std::fs::write(&path, filmcraft_format::encode_with_view(&s.project, Some(&s.project_view()), false)).unwrap();
    super::set_test_headless();
    let mut h = opened_at(&path);
    h.execute("playhead.set", json!({"seconds": 8})).unwrap();
    h.execute("file.save", json!({})).unwrap();
    assert!(has_view_inside(&path), "the view stays inside");
    assert!(!d.data().join(super::FOLDER).exists(), "no side file anywhere");

    // the window then opens it where the headless save left it, and moves it out
    set_test_dir(Some(d.data()));
    let mut w = opened_at(&path);
    assert_eq!(w.playhead(), h.playhead(), "the window opens at the view the headless save kept");
    w.execute("playhead.set", json!({"seconds": 2})).unwrap();
    w.execute("file.save", json!({})).unwrap();
    assert!(!has_view_inside(&path));
    let kept = std::fs::read(side_file(&d.data(), &path)).unwrap();

    // a film whose view is in the window's side file: a headless save writes no default view over it
    super::set_test_headless();
    let mut h = opened_at(&path);
    h.execute("markers.add", json!({"seconds": 1, "name": "x"})).unwrap();
    h.execute("file.save", json!({})).unwrap();
    assert!(!has_view_inside(&path), "no default view inside to win over the window's");
    assert_eq!(std::fs::read(side_file(&d.data(), &path)).unwrap(), kept, "the side file is untouched");
    set_test_dir(Some(d.data()));
    assert_eq!(opened_at(&path).playhead(), w.playhead(), "the window still opens at its own view");
}
