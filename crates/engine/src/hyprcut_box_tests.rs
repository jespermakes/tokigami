//! Tests of [`crate::hyprcut_box`]: the plain layout a new film gets, a film in a shared folder
//! never gets box folders, his numbered boxes resolve as they are, Move relinks, and Gather
//! copies, relinks and never overwrites.

use super::*;
use crate::media_test_util::{make_movie, session_with};
use filmcraft_media::DemoScene;

fn names(list: &[(&str, bool)]) -> Vec<(String, bool)> {
    list.iter().map(|(n, d)| (n.to_string(), *d)).collect()
}

fn file_path_of(s: &Session, item: u64) -> String {
    match &s.project.item(ItemId(item)).and_then(|i| i.as_media()).map(|m| m.media.clone()) {
        Some(MediaRef::File { path }) => s.media.follow(path).unwrap_or_else(|_| path.clone()),
        _ => String::new(),
    }
}

#[test]
fn a_new_film_gets_its_own_folder_with_the_plain_layout() {
    let place = tempfile::tempdir().unwrap();
    let script = place.path().join("my words.md");
    std::fs::write(&script, "## One\nHello there.\n").unwrap();
    let film = make_new(place.path(), "Door", Some(&script)).unwrap();
    assert_eq!(film, place.path().join("Door").join("Door.tokigami"));
    for sub in PLAIN_DIRS {
        assert!(place.path().join("Door").join(sub).is_dir(), "{sub} is made up front");
    }
    assert!(place.path().join("Door/script/my words.md").is_file(), "the script lands in script/");
    assert!(script.is_file(), "the original stays where it was");
    let film_box = box_dir(&film.to_string_lossy()).unwrap();
    assert_eq!(box_subdir(&film_box, Role::VoRaw), place.path().join("Door/sound/vo/raw"));
    assert_eq!(box_subdir(&film_box, Role::Exports), place.path().join("Door/exports"));
    // a folder of that name with something in it is not taken over
    std::fs::create_dir_all(place.path().join("Shed")).unwrap();
    std::fs::write(place.path().join("Shed/notes.txt"), "mine").unwrap();
    assert!(make_new(place.path(), "Shed", None).is_err());
}

#[test]
fn a_film_saved_straight_into_documents_is_in_a_shared_folder() {
    let home = PathBuf::from("/home/someone");
    let docs = home.join("Documents");
    let standard = vec![(home.clone(), String::new()), (docs.clone(), "Documents".to_string())];
    let film = "test.tokigami";
    assert_eq!(judge(&docs, film, None, &names(&[(film, false)]), &standard), Check::Shared(Shared::Standard("Documents".into())));
    assert_eq!(judge(&home, film, None, &names(&[(film, false)]), &standard), Check::Shared(Shared::Home));
    let written = names(&[(film, false), ("2-sound", true), ("script", true)]);
    assert_eq!(
        judge(&docs, film, None, &written, &standard),
        Check::Shared(Shared::Standard("Documents".into())),
        "takes written there before the film folder do not make Documents a box"
    );
    let own = home.join("Videos/Tokigami/test");
    assert_eq!(
        judge(&own, film, None, &names(&[(film, false), ("test.tokigami~1", false), ("sound", true), (".x.lock", false)]), &standard),
        Check::Box(Layout::Plain)
    );
    assert_eq!(
        judge(&own, film, None, &names(&[(film, false), ("other.tokigami", false)]), &standard),
        Check::Shared(Shared::OtherFilm("other.tokigami".into()))
    );
    assert_eq!(judge(&own, film, None, &names(&[(film, false), ("tax 2025.pdf", false)]), &standard), Check::Shared(Shared::Unrelated("tax 2025.pdf".into())));
}

#[test]
fn a_film_in_a_shared_folder_never_gets_box_folders_written_there() {
    let shared = tempfile::tempdir().unwrap();
    let clip = shared.path().join("clip.mov");
    make_movie(&clip, DemoScene::Aurora, 64, 36, 6);
    std::fs::write(shared.path().join("letter.odt"), "not a film's").unwrap();
    let (mut s, _, _) = session_with(&[&clip]);
    let film = shared.path().join("test.tokigami");
    s.execute("file.saveAs", json!({"path": film.to_string_lossy()})).unwrap();
    crate::hyprcut_save::wait(&mut s);
    let before: HashSet<String> = std::fs::read_dir(shared.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let script = tempfile::tempdir().unwrap();
    std::fs::write(script.path().join("s.md"), "## One\nHello.\n").unwrap();
    let err = s.execute("record.import", json!({"path": script.path().join("s.md").to_string_lossy()})).unwrap_err().to_string();
    assert!(err.contains("Move Film into Its Own Folder"), "{err}");
    assert!(s.execute("record.folder", json!({})).is_err());
    assert!(s.execute(GATHER, json!({"confirm": true})).is_err());
    let after: HashSet<String> = std::fs::read_dir(shared.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let new: Vec<&String> = after.difference(&before).collect();
    assert!(new.is_empty(), "nothing written into the shared folder: {new:?}");
    assert!(export_dir(&s).is_none_or(|d| !d.starts_with(shared.path().join("exports"))), "exports do not default to a box folder there");
}

#[test]
fn his_numbered_boxes_resolve_as_they_are() {
    let project = tempfile::tempdir().unwrap();
    for d in ["1-footage", "2-sound/vo", "3-art", "4-exports", "5-notes", "tokigami"] {
        std::fs::create_dir_all(project.path().join(d)).unwrap();
    }
    std::fs::write(project.path().join("project.txt"), "x").unwrap();
    let film = project.path().join("tokigami/cut.tokigami");
    std::fs::write(&film, "").unwrap();
    let path = film.to_string_lossy().into_owned();
    assert_eq!(check(&path), Some(Check::Box(Layout::Numbered)), "project.txt and his folders do not make it shared");
    let b = box_dir(&path).unwrap();
    assert_eq!(b, project.path());
    assert_eq!(box_subdir(&b, Role::VoRaw), project.path().join("2-sound/vo/raw"));
    assert_eq!(box_subdir(&b, Role::Art), project.path().join("3-art"));
    assert_eq!(box_subdir(&b, Role::Exports), project.path().join("4-exports"));
    assert_eq!(crate::hyprcut_record::out_dir(&b), project.path().join("2-sound/vo/raw"), "Record's takes go where they always went");
    // a film saved beside many others in a numbered folder is still in its box
    let loose = project.path().join("granat.tokigami");
    std::fs::write(project.path().join("sander.prproj"), "").unwrap();
    assert_eq!(check(&loose.to_string_lossy()), Some(Check::Box(Layout::Numbered)));
}

#[test]
fn move_into_its_own_folder_keeps_every_link_and_takes_the_backups() {
    let shared = tempfile::tempdir().unwrap();
    let clip = shared.path().join("clip.mov");
    make_movie(&clip, DemoScene::Aurora, 64, 36, 6);
    let (mut s, items, _) = session_with(&[&clip]);
    let film = shared.path().join("Door.tokigami");
    s.execute("file.saveAs", json!({"path": film.to_string_lossy()})).unwrap();
    crate::hyprcut_save::wait(&mut s);
    std::fs::write(shared.path().join("Door.tokigami~1"), "older").unwrap();
    std::fs::create_dir_all(shared.path().join("Auto-Save")).unwrap();
    std::fs::write(shared.path().join("Auto-Save/Door.tokigami-2026-12-19_10-00-00-1.fcproj"), "dated").unwrap();
    let data = tempfile::tempdir().unwrap();
    assert_eq!(auto_save_dir(&film, data.path(), true), Some(data.path().join("Auto-Save")), "Auto Save never writes into a shared folder");
    std::fs::write(shared.path().join("other film.tokigami"), "").unwrap();
    let plan = s.execute(MOVE, json!({})).unwrap();
    assert_eq!(plan["moved"], false, "without confirm it only says where");
    assert!(film.is_file());
    let r = s.execute(MOVE, json!({"confirm": true})).unwrap();
    let to = shared.path().join("Door/Door.tokigami");
    assert_eq!(r["to"], json!(to));
    assert_eq!(s.path.as_deref(), Some(to.to_string_lossy().as_ref()));
    assert!(to.is_file() && !film.exists(), "the film moved");
    assert!(shared.path().join("Door/Door.tokigami~1").is_file(), "its kept version came along");
    assert!(shared.path().join("Door/Auto-Save/Door.tokigami-2026-12-19_10-00-00-1.fcproj").is_file(), "its Auto Save copies came along");
    assert!(!shared.path().join("Auto-Save").exists(), "the emptied Auto-Save folder went");
    assert_eq!(auto_save_dir(&to, data.path(), true), None, "in its own folder Auto Save is beside the film again");
    assert!(shared.path().join("other film.tokigami").is_file(), "another film stays where it is");
    // opened again from its new place, the clip is still found
    s.execute("file.open", json!({"path": to.to_string_lossy(), "force": true})).unwrap();
    let st = s.execute("media.status", json!({"item": items[0].0})).unwrap();
    assert_ne!(st[0]["status"], "offline", "{st}");
    assert_eq!(Path::new(&file_path_of(&s, items[0].0)), clip.as_path());
    assert!(s.execute(MOVE, json!({"confirm": true})).is_err(), "a film in its own folder is not moved again");
}

#[test]
fn gather_copies_into_the_box_relinks_in_one_step_and_never_overwrites() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("card A");
    std::fs::create_dir_all(&src).unwrap();
    let clip = src.join("P100.mov");
    make_movie(&clip, DemoScene::Aurora, 64, 36, 6);
    let (mut s, items, _) = session_with(&[&clip]);
    let film = make_new(root.path(), "Shed", None).unwrap();
    s.execute("file.saveAs", json!({"path": film.to_string_lossy()})).unwrap();
    crate::hyprcut_save::wait(&mut s);
    // a file of the same name is already where the copy goes
    let taken = root.path().join("Shed/footage/card A/P100.mov");
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, "his own file").unwrap();
    let plan = s.execute(GATHER, json!({})).unwrap();
    assert_eq!(plan["files"], 1, "{plan}");
    assert!(plan["bytes"].as_u64().unwrap() > 0, "the size is reported first");
    let undo_before = s.history.undo.len();
    let r = s.execute(GATHER, json!({"confirm": true})).unwrap();
    assert_eq!(r["copied"], 1, "{r}");
    assert_eq!(std::fs::read(&taken).unwrap(), b"his own file", "never overwritten");
    let copy = root.path().join("Shed/footage/card A/P100-2.mov");
    assert!(copy.is_file());
    assert!(clip.is_file(), "the original stays");
    assert_eq!(Path::new(&file_path_of(&s, items[0].0)), copy.as_path(), "relinked to the copy: {r}");
    assert_eq!(s.history.undo.len(), undo_before + 1, "one undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(Path::new(&file_path_of(&s, items[0].0)), clip.as_path());
    s.execute("edit.redo", json!({})).unwrap();
    let again = s.execute(GATHER, json!({})).unwrap();
    assert_eq!(again["files"], 0, "everything is in the box now: {again}");
}

#[test]
fn a_cancelled_copy_leaves_no_half_file() {
    let root = tempfile::tempdir().unwrap();
    let from = root.path().join("big.bin");
    std::fs::write(&from, vec![7u8; 1 << 20]).unwrap();
    let to_dir = root.path().join("box/footage");
    let plan = vec![Copy { item: 1, from: from.to_string_lossy().into_owned(), to_dir: to_dir.to_string_lossy().into_owned(), bytes: 1 << 20 }];
    let progress = Progress::default();
    progress.cancel.store(true, Ordering::Relaxed);
    let out = copy_all(&plan, &progress);
    assert!(out.cancelled && out.pairs.is_empty());
    assert!(std::fs::read_dir(&to_dir).map_or(true, |mut d| d.next().is_none()), "no half-copied file left");
}

/// A folder that cannot be read (gone, or no permission) is not known to be a box: the stock
/// default holds, beside the film. It used to read as an empty box, so the default export folder
/// depended on whether the look's worker beat the caller.
#[test]
fn a_folder_that_cannot_be_read_is_not_a_box() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("not-there/cut.tokigami").to_string_lossy().into_owned();
    assert_eq!(check(&path), None, "nothing is known about a folder that is not there");
    assert_eq!(status(&path), None, "and the window's look finds nothing either");
    let s = Session { path: Some(path), ..Default::default() };
    assert_eq!(export_dir(&s), None, "exports keep the stock default");
}
