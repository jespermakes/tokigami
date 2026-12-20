//! A script's name, its text out of the film, and its beats as markers on the open sequence.

use serde_json::{Value, json};

use super::{BEATS, EXPORT_TEXT, RENAME, TEXT, is_beat};
use crate::Session;

/// The demo film with a three-beat script; the script's item id.
fn with_script(text: &str) -> (Session, u64) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let item = s.execute("script.importText", json!({"name": "Untitled Script", "text": text})).unwrap()["item"].as_u64().unwrap();
    (s, item)
}

const THREE: &str = "Open on the workbench.\n\nThe old door comes off its hinges, and the rot shows where water sat for years.\nIt hangs again, square.\n";

fn beat_markers(s: &Session) -> Vec<filmcraft_project::Marker> {
    s.active_sequence().unwrap().markers.iter().filter(|m| is_beat(m)).cloned().collect()
}

#[test]
fn beats_lie_end_to_end_from_the_playhead_as_one_undo_step_and_a_second_run_replaces_them() {
    let (mut s, _) = with_script(THREE);
    s.set_playhead(filmcraft_time::Tick(filmcraft_time::TICKS_PER_SECOND * 3));
    let from = s.playhead();
    let steps = s.history.undo.len();
    let r = s.execute(BEATS, json!({})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    assert_eq!(r["by"], "line", "no scene label: a beat per line with words");
    let m = beat_markers(&s);
    assert_eq!(m.len(), 3, "the blank line is no beat");
    assert_eq!(m[0].start, from);
    for pair in m.windows(2) {
        assert_eq!(pair[0].start.0 + pair[0].duration.0, pair[1].start.0, "each beat starts where the one before ends");
    }
    assert!(m[1].duration > m[0].duration, "a longer line takes longer to say");
    assert!(m[1].comment.contains("rot shows"), "the comment holds the beat's words");
    // again: the old set goes, other markers stay
    s.execute("markers.add", json!({"target": "program", "name": "mine"})).unwrap();
    let r = s.execute(BEATS, json!({"fit": 120})).unwrap();
    assert_eq!(r["replaced"], 3);
    let m = beat_markers(&s);
    assert_eq!(m.len(), 3);
    let total: i64 = m.iter().map(|m| m.duration.0).sum();
    assert!((total as f64 / filmcraft_time::TICKS_PER_SECOND as f64 - 120.0).abs() < 0.01, "fit fills the film's length");
    assert!(s.active_sequence().unwrap().markers.iter().any(|m| m.name == "mine"), "a marker of the user's stays");
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert!(beat_markers(&s).is_empty(), "undo takes the beats away");
}

#[test]
fn a_scene_label_makes_the_lines_up_to_the_next_label_one_beat() {
    let (mut s, item) = with_script(THREE);
    let doc = s.execute("script.inspect", json!({"item": item})).unwrap();
    let ids: Vec<u64> = doc["document"]["lines"].as_array().unwrap().iter().filter_map(|l| l["id"].as_u64()).collect();
    s.execute("script.setLabel", json!({"item": item, "line": ids[0], "scene": "1"})).unwrap();
    s.execute("script.setLabel", json!({"item": item, "line": ids[2], "scene": "2"})).unwrap();
    let r = s.execute(BEATS, json!({})).unwrap();
    assert_eq!(r["by"], "scene");
    let m = beat_markers(&s);
    assert_eq!(m.len(), 2);
    assert!(m[1].comment.contains("rot shows") && m[1].comment.contains("square"), "scene 2 holds both its lines");
    assert_eq!(s.execute(BEATS, json!({"by": "line"})).unwrap()["beats"].as_array().unwrap().len(), 3, "by line still splits them");
}

#[test]
fn rename_takes_the_only_script_and_needs_an_item_when_there_are_two() {
    let (mut s, item) = with_script(THREE);
    s.execute(RENAME, json!({"name": "Promo beats"})).unwrap();
    assert_eq!(s.project.item(filmcraft_project::ItemId(item)).unwrap().name, "Promo beats");
    assert!(s.execute(RENAME, json!({"name": "  "})).is_err(), "a blank name is refused");
    s.execute("script.create", json!({"name": "Second"})).unwrap();
    assert!(s.execute(RENAME, json!({"name": "x"})).is_err(), "two scripts: which one?");
    s.execute(RENAME, json!({"item": item, "name": "x"})).unwrap();
}

#[test]
fn exported_text_reads_back_into_the_same_lines() {
    let (mut s, item) = with_script(THREE);
    let dir = std::env::temp_dir().join(format!("hc-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("promo");
    let r = s.execute(EXPORT_TEXT, json!({"item": item, "path": path.to_str().unwrap()})).unwrap();
    let written = r["path"].as_str().unwrap().to_string();
    assert!(written.ends_with(".txt"), "a path without extension gets .txt");
    let back = std::fs::read_to_string(&written).unwrap();
    let again = s.execute("script.importText", json!({"name": "back", "text": back})).unwrap()["item"].as_u64().unwrap();
    let text = |s: &mut Session, item: u64| -> Value { s.execute(TEXT, json!({"item": item})).unwrap()["text"].clone() };
    assert_eq!(text(&mut s, again), text(&mut s, item));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_keys_are_free() {
    let sh = crate::shortcuts::Shortcuts::default();
    for id in [RENAME, BEATS] {
        let key = sh.primary(id).unwrap_or_else(|| panic!("{id} has no key"));
        let others: Vec<_> =
            sh.commands().into_iter().filter(|c| c.id != id && sh.primary(c.id.as_ref()).as_deref() == Some(key.as_str())).map(|c| c.id).collect();
        assert!(others.is_empty(), "{id}'s key {key} is also on {others:?}");
    }
}

#[test]
fn p_and_n_bring_a_script_in_only_from_the_script_panel() {
    let mut s = Session::default();
    let list = s.execute("shortcuts.list", json!({})).unwrap();
    let rows = |id: &str| -> Vec<Value> {
        list.as_array()
            .or_else(|| list["commands"].as_array())
            .unwrap()
            .iter()
            .filter(|c| c["id"] == id)
            .flat_map(|c| c["shortcuts"].as_array().cloned().unwrap_or_default())
            .collect()
    };
    for (id, key) in [(super::PICK, "P"), (super::WRITE, "N")] {
        let keys = rows(id);
        assert!(!keys.is_empty(), "{id} has a key");
        assert!(keys.iter().all(|k| k["keys"] == key && k["panel"] == "Script"), "{id}: only {key} in the Script panel: {keys:?}");
    }
    for (tool, key) in [("tool.pen", "P"), ("tool.rollingEdit", "N")] {
        let keys = rows(tool);
        assert!(keys.is_empty() || keys.iter().any(|k| k["keys"] == key && k["panel"].is_null()), "{tool} keeps {key} everywhere else: {keys:?}");
    }
}

#[test]
fn a_picked_file_becomes_a_script_named_after_it() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let dir = std::env::temp_dir().join(format!("hc-script-pick-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("door promo.md");
    std::fs::write(&path, "\u{feff}## Open\r\nOpen on the workbench.\r\n").unwrap();
    let item = s.execute(super::PICK, json!({"path": path.to_str().unwrap()})).unwrap()["item"].as_u64().unwrap();
    let it = s.project.item(filmcraft_project::ItemId(item)).unwrap();
    assert_eq!(it.name, "door promo");
    let text = s.execute(TEXT, json!({"item": item})).unwrap()["text"].as_str().unwrap().to_string();
    assert_eq!(text, "## Open\nOpen on the workbench.\n", "no byte-order mark, no carriage returns");
    assert!(s.execute(super::PICK, json!({"path": dir.join("missing.md").to_str().unwrap()})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without the window: a second picked file replaces the film's script (one script per
/// film), Write opens it, and the file copy a save writes is never written over an outside edit
/// unless forced.
#[test]
fn one_script_per_film_and_its_file_copy_keeps_an_outside_edit() {
    let dir = std::env::temp_dir().join(format!("hc-script-one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("door.fcproj").to_string_lossy()})).unwrap();
    let scripts = |s: &Session| s.project.items.values().filter(|it| it.as_script().is_some()).count();
    std::fs::write(dir.join("first.md"), "First draft.\n").unwrap();
    std::fs::write(dir.join("second.md"), "Second draft.\n").unwrap();
    let a = s.execute(super::PICK, json!({"path": dir.join("first.md").to_string_lossy()})).unwrap()["item"].as_u64();
    let b = s.execute(super::PICK, json!({"path": dir.join("second.md").to_string_lossy()})).unwrap()["item"].as_u64();
    assert_eq!(a, b, "the second file replaces the film's script");
    assert_eq!(scripts(&s), 1);
    assert_eq!(s.execute(super::WRITE, json!({})).unwrap()["item"].as_u64(), a, "Write opens the one there is");
    assert_eq!(scripts(&s), 1);

    let written = s.execute(super::MIRROR, json!({})).unwrap();
    let file = std::path::PathBuf::from(written["path"].as_str().unwrap());
    assert!(file.starts_with(dir.join("script")) && std::fs::read_to_string(&file).unwrap().contains("Second draft"));
    std::fs::write(&file, "Edited in another editor.\n").unwrap();
    let asked = s.execute(super::MIRROR, json!({})).unwrap();
    assert_eq!(asked["outsideEdit"], true);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Edited in another editor.\n", "never a silent overwrite");
    s.execute(super::MIRROR, json!({"force": true})).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("Second draft"), "forced, the film's version goes over it");
    let _ = std::fs::remove_dir_all(&dir);
}
