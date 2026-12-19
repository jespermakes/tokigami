// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tokigami-settings-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn an_old_file_in_the_data_folder_is_copied_and_kept() {
    let dir = temp("same");
    std::fs::write(dir.join("hyprcut-look"), "omarchy\n").unwrap();
    std::fs::write(dir.join("hyprcut-kits.json"), r#"{"home":"/mnt/x/kits"}"#).unwrap();
    let moved = move_old(&dir, None);
    assert_eq!(moved.len(), 2, "{moved:?}");
    assert_eq!(std::fs::read_to_string(dir.join(LOOK)).unwrap(), "omarchy\n");
    assert_eq!(read_text(&dir, KITS), r#"{"home":"/mnt/x/kits"}"#);
    assert!(dir.join("hyprcut-look").is_file(), "an older build started again still finds its own");
    assert!(move_old(&dir, None).is_empty(), "a second start copies nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_old_file_in_the_old_folder_is_picked_up() {
    let base = temp("old-folder");
    let (new, old) = (base.join("tokigami"), base.join("hyprcut"));
    std::fs::create_dir_all(&new).unwrap();
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("hyprcut-agent.json"), r#"{"agent":"codex"}"#).unwrap();
    move_old(&new, Some(&old));
    assert_eq!(read_text(&new, AGENT), r#"{"agent":"codex"}"#);
    assert!(old.join("hyprcut-agent.json").is_file(), "the old folder is left as it was");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_under_the_new_name_wins() {
    let dir = temp("new-wins");
    std::fs::write(dir.join("hyprcut-timeline"), "old\n").unwrap();
    std::fs::write(dir.join(TIMELINE), "new\n").unwrap();
    assert!(move_old(&dir, None).is_empty());
    assert_eq!(read_text(&dir, TIMELINE), "new\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_failed_copy_still_reads_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp("failed");
    std::fs::write(dir.join("hyprcut-record-tab"), "off\n").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let moved = move_old(&dir, None);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(moved.as_slice(), [(RECORD_TAB, Moved::Failed(..))]), "{moved:?}");
    assert!(!dir.join(RECORD_TAB).exists());
    assert_eq!(read_text(&dir, RECORD_TAB), "off\n", "the setting is still read under its old name");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn kept_files_land_whole_after_flush() {
    let dir = temp("keep");
    for i in 0..20 {
        keep(dir.join(LOOK), format!("{i}\n").into_bytes());
    }
    assert!(flush(std::time::Duration::from_secs(10)));
    assert_eq!(std::fs::read_to_string(dir.join(LOOK)).unwrap(), "19\n", "the newest bytes win");
    let _ = std::fs::remove_dir_all(&dir);
}
