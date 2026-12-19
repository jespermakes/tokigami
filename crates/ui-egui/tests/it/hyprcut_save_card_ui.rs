//! Tokigami (Jesper Makes fork): a failed save stays on screen until he acts (improvement spec
//! RE-05). The status line it used to be was erased by the next status.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

driver!(Driver);

#[cfg(unix)]
#[test]
fn a_failed_save_raises_a_card_that_outlives_the_status_line() {
    use std::os::unix::fs::PermissionsExt;
    filmcraft_ui_egui::hyprcut::enable();
    let dir = std::env::temp_dir().join(format!("tk-save-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let film = dir.join("film.fcproj").to_string_lossy().into_owned();
    let mut session = demo_session();
    session.execute("file.saveAs", json!({"path": film})).unwrap();
    let (harness, tx) = launch(session, builder());
    let mut d = start(Driver { harness, tx });
    d.exec("sequence.addEdit", json!({"seconds": 1.0}));
    // the folder turns read-only: the atomic write cannot make its temp file there
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    d.ok("ui.menu.invoke", json!({"id": "file.save", "params": {"background": true}}));
    for _ in 0..50 {
        d.frames(2);
        if d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem"}))["open"] == true {
            break;
        }
    }
    // other news takes the status line
    d.app().ui.status = "Something else happened".into();
    d.frames(100);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let card = d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem"}));
    assert_eq!(card["open"], true, "{card}");
    assert_eq!(card["path"], film.as_str());
    assert!(d.has("saveProblem.saveAs"), "Save As is on the card");
    assert!(d.app().session.is_dirty(), "the film stays unsaved");

    // the folder is writable again: Try Again saves and the card goes
    d.ok("ui.click", json!({"id": "saveProblem.retry"}));
    for _ in 0..50 {
        d.frames(2);
        if !d.app().session.is_dirty() {
            break;
        }
    }
    d.frames(2);
    assert!(!d.app().session.is_dirty(), "Try Again saved the film");
    assert_eq!(d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem"}))["open"], false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// RE-04: a save over a film someone else changed on disk is refused onto the card, which offers
/// Keep Mine (save over it) and Take Theirs.
#[test]
fn a_film_changed_on_disk_is_caught_and_keep_mine_saves_over_it() {
    filmcraft_ui_egui::hyprcut::enable();
    let dir = std::env::temp_dir().join(format!("tk-save-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let film = dir.join("film.fcproj").to_string_lossy().into_owned();
    let mut session = demo_session();
    session.execute("file.saveAs", json!({"path": film})).unwrap();
    let mut theirs = (*session.project).clone();
    theirs.name = "edited from the command line".into();
    let theirs = filmcraft_format::encode(&theirs, false);
    let (harness, tx) = launch(session, builder());
    let mut d = start(Driver { harness, tx });
    d.exec("sequence.addEdit", json!({"seconds": 1.0}));
    std::fs::write(&film, &theirs).unwrap();
    d.ok("ui.menu.invoke", json!({"id": "file.save", "params": {"background": true}}));
    for _ in 0..50 {
        d.frames(2);
        if d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem"}))["open"] == true {
            break;
        }
    }
    d.frames(2);
    let card = d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem"}));
    assert_eq!(card["title"], "The film changed on disk", "{card}");
    assert!(d.has("saveProblem.keepMine") && d.has("saveProblem.takeTheirs"));
    assert_eq!(std::fs::read(&film).unwrap(), theirs, "their change is still there");
    d.ok("ui.menu.invoke", json!({"id": "hyprcut.saveProblem", "params": {"keepMine": true}}));
    for _ in 0..50 {
        d.frames(2);
        if !d.app().session.is_dirty() {
            break;
        }
    }
    assert!(!d.app().session.is_dirty(), "Keep Mine saved the film");
    assert_ne!(std::fs::read(&film).unwrap(), theirs);
    let _ = std::fs::remove_dir_all(&dir);
}
