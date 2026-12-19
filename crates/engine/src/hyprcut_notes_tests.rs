//! Story notes: kept in the film's stock notes field, one undo step per edit, read by the cut sheet
//! and the agent's context.

use serde_json::{Value, json};

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn notes(s: &mut Session) -> String {
    s.execute("hyprcut.notes.get", json!({})).unwrap()["text"].as_str().unwrap().to_string()
}

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hc-notes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const STORY: &str = "For: the door short, how a door is hung.\nWho: woodworkers starting out.\nOpen: the ending is too long.";

#[test]
fn a_tokigami_keeps_its_story_notes_and_its_filmcraft_copy_carries_them_to_a_filmcraft_reader() {
    let dir = folder("reader");
    let path = dir.join("door.tokigami").to_string_lossy().into_owned();
    let mut s = demo();
    s.execute("hyprcut.notes.set", json!({"text": STORY})).unwrap();
    s.execute("file.saveAs", json!({"path": path})).unwrap();

    // a lean .tokigami (AF-9): our reader sees the notes
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(filmcraft_format::decode(&bytes).unwrap().project.notes, STORY);
    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!(notes(&mut t), STORY, "reopened, the notes are back");

    // its FilmCraft copy: stock's own reader opens it with the notes, and it holds only stock keys
    let copy = s.execute(crate::hyprcut_filmcraft_copy::ID, json!({})).unwrap()["path"].as_str().unwrap().to_string();
    let copied = std::fs::read(&copy).unwrap();
    assert!(filmcraft_format::hyprcut_lean::filmcraft_reads(&copied), "the stock reader opens the copy");
    assert_eq!(filmcraft_format::decode(&copied).unwrap().project.notes, STORY, "with the notes");
    let doc: Value = serde_json::from_slice(&copied).unwrap();
    let stock = ["format", "schema_version", "generator", "project", "view"];
    let keys: Vec<&String> = doc.as_object().unwrap().keys().collect();
    assert!(keys.iter().all(|k| stock.contains(&k.as_str())), "no envelope key a FilmCraft build does not know: {keys:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_fcproj_with_story_notes_is_byte_for_byte_what_stock_project_notes_write() {
    let dir = folder("stock");
    // the same name in two folders: the project takes its name from the file
    std::fs::create_dir_all(dir.join("ours")).unwrap();
    std::fs::create_dir_all(dir.join("stock")).unwrap();
    let ours = dir.join("ours/door.fcproj").to_string_lossy().into_owned();
    let theirs = dir.join("stock/door.fcproj").to_string_lossy().into_owned();
    let mut a = demo();
    a.execute("hyprcut.notes.set", json!({"text": STORY})).unwrap();
    a.execute("file.saveAs", json!({"path": ours})).unwrap();
    let mut b = demo();
    b.execute("project.setNotes", json!({"text": STORY})).unwrap();
    b.execute("file.saveAs", json!({"path": theirs})).unwrap();
    assert_eq!(std::fs::read(&ours).unwrap(), std::fs::read(&theirs).unwrap(), "the same bytes as stock's own notes edit");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_edit_is_one_undo_step_and_an_unchanged_one_is_none() {
    let mut s = demo();
    let steps = s.history.undo.len();
    s.execute("hyprcut.notes.set", json!({"text": "For: the door"})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    let r = s.execute("hyprcut.notes.set", json!({"text": "For: the door"})).unwrap();
    assert_eq!(r["changed"], json!(false));
    assert_eq!(s.history.undo.len(), steps + 1, "the same text makes no step");

    // typing: calls with one merge key share a step
    s.execute("hyprcut.notes.set", json!({"text": "For: the door s", "merge": "k"})).unwrap();
    s.execute("hyprcut.notes.set", json!({"text": "For: the door short", "merge": "k"})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 2, "typing is one step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(notes(&mut s), "For: the door", "undo takes the typing back as one");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(notes(&mut s).is_empty(), "and the first edit");
}

#[test]
fn append_adds_one_line_and_bad_calls_change_nothing() {
    let mut s = demo();
    s.execute("hyprcut.notes.set", json!({"append": "For: the door"})).unwrap();
    s.execute("hyprcut.notes.set", json!({"append": "Open: the ending"})).unwrap();
    assert_eq!(notes(&mut s), "For: the door\nOpen: the ending", "each append is a line of its own");

    let before = notes(&mut s);
    let steps = s.history.undo.len();
    assert!(s.execute("hyprcut.notes.set", json!({"text": "x", "append": "y"})).is_err(), "both is refused");
    assert!(s.execute("hyprcut.notes.set", json!({})).is_err(), "neither is refused");
    assert!(s.execute("hyprcut.notes.set", json!({"text": 3})).is_err(), "a number is refused");
    let huge = "a".repeat(super::MAX_BYTES + 1);
    assert!(s.execute("hyprcut.notes.set", json!({"text": huge})).is_err(), "too long is refused");
    assert_eq!(notes(&mut s), before, "the notes are unchanged");
    assert_eq!(s.history.undo.len(), steps, "and no undo step was made");
}

#[test]
fn the_cut_sheet_shows_the_notes_and_a_notes_change_never_makes_it_stale() {
    let mut s = demo();
    let empty = s.execute("hyprcut.sheet", json!({})).unwrap();
    assert!(empty["sheet"].as_str().unwrap().contains("story notes: none yet"), "an empty film says so");

    s.execute("hyprcut.notes.set", json!({"text": STORY})).unwrap();
    let with = s.execute("hyprcut.sheet", json!({})).unwrap();
    let text = with["sheet"].as_str().unwrap().to_string();
    for line in STORY.lines() {
        assert!(text.contains(&format!("# | {line}")), "the sheet carries `{line}`");
    }
    assert_eq!(with["stamp"], empty["stamp"], "the notes are not in the stamp");

    // a sheet made before the notes changed still applies, and the sheet's notes lines are read only
    let steps = s.history.undo.len();
    s.execute("hyprcut.notes.set", json!({"append": "Open: music"})).unwrap();
    let edited = text.replace("# | Who: woodworkers starting out.", "# | Who: nobody");
    s.execute("hyprcut.sheet.apply", json!({"sheet": edited})).expect("an older sheet is not stale for a notes change");
    assert_eq!(s.history.undo.len(), steps + 1, "only the notes edit made a step; the sheet ran nothing");
    assert!(notes(&mut s).contains("Who: woodworkers starting out."), "editing notes in a sheet changes nothing");
}

#[test]
fn the_agent_is_told_the_story_notes() {
    let mut s = demo();
    let film = s.execute("hyprcut.agent.context", json!({})).unwrap()["film"].as_str().unwrap().to_string();
    assert!(film.contains("Story notes: none yet"), "an empty film says so");
    s.execute("hyprcut.notes.set", json!({"text": STORY})).unwrap();
    let film = s.execute("hyprcut.agent.context", json!({})).unwrap()["film"].as_str().unwrap().to_string();
    assert!(film.contains("Open: the ending is too long."), "the agent reads the notes");
}
