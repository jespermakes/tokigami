//! Agent turns on the engine side: a dry run leaves his film as it was, clean included (RE-07),
//! and a whole agent turn is one undo step that Cancel takes back (AG-01).

use std::sync::Arc;

use serde_json::json;

use crate::Session;

fn clean_demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.saved_revision = s.revision;
    assert!(!s.is_dirty(), "the premise: a clean film");
    s
}

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

/// The sheet with its first marker line marked for deletion.
fn delete_first_marker(text: &str) -> String {
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.starts_with('m') && l[1..].starts_with(|c: char| c.is_ascii_digit()) {
                done = true;
                format!("-{l}")
            } else {
                l.to_string()
            }
        })
        .collect();
    assert!(done, "the film has a marker line");
    out.join("\n") + "\n"
}

#[test]
fn a_dry_run_keeps_a_clean_film_clean_and_journals_none_of_its_steps() {
    let mut s = clean_demo();
    s.execute("markers.add", json!({"seconds": 1.0})).unwrap();
    s.saved_revision = s.revision;
    let text = delete_first_marker(&sheet(&mut s));
    let (before, journal, undo) = (Arc::clone(&s.project), s.journal.len(), s.history.undo.len());
    let r = s.execute("hyprcut.sheet.apply", json!({"sheet": text, "dryRun": true})).unwrap();
    assert!(r["applied"].as_u64().is_some_and(|n| n > 0), "the dry run found work: {r}");
    assert!(Arc::ptr_eq(&s.project, &before), "the film is the one from before");
    assert!(!s.is_dirty(), "a dry run does not ask him to save");
    assert_eq!(s.history.undo.len(), undo, "no undo step");
    let steps: Vec<_> = s.journal[journal..].iter().map(|(id, _)| id.as_str()).filter(|id| *id != "hyprcut.sheet.apply").collect();
    assert!(steps.is_empty(), "the steps it took back are not in the journal: {steps:?}");
}

#[test]
fn a_failed_group_on_a_dirty_film_leaves_it_dirty() {
    let mut s = clean_demo();
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
    assert!(s.is_dirty());
    let _ = s.edit_group("x", |s| {
        s.execute("sequence.addEdit", json!({"seconds": 2.0}))?;
        Err::<(), _>(crate::EngineError::Other("no".into()))
    });
    assert!(s.is_dirty(), "the edit from before the group is still unsaved");
}

/// `n` edits the agent makes over the control door.
fn agent_edits(s: &mut Session, n: usize) {
    s.hyprcut_door = true;
    for i in 0..n {
        s.execute("markers.add", json!({"seconds": 0.5 + i as f64 * 0.25, "name": format!("a{i}")})).unwrap();
    }
    s.hyprcut_door = false;
}

#[test]
fn a_turn_of_twenty_edits_is_one_undo_step_that_restores_the_film() {
    let mut s = clean_demo();
    let (before, undo) = ((*s.project).clone(), s.history.undo.len());
    s.execute("hyprcut.agent.begin", json!({"label": "Mark the beats"})).unwrap();
    agent_edits(&mut s, 20);
    s.execute("hyprcut.agent.end", json!({})).unwrap();
    assert_eq!(s.history.undo.len(), undo + 1, "one step for the whole turn");
    assert!(s.history.undo.last().is_some_and(|u| u.0.contains("Mark the beats")), "named after the request");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(*s.project == before, "one Ctrl+Z restores the film");
}

#[test]
fn cancel_takes_the_whole_turn_back_and_a_clean_film_stays_clean() {
    let mut s = clean_demo();
    let (before, undo) = (Arc::clone(&s.project), s.history.undo.len());
    s.execute("hyprcut.agent.begin", json!({"label": "x"})).unwrap();
    agent_edits(&mut s, 5);
    let r = s.execute("hyprcut.agent.end", json!({"cancel": true})).unwrap();
    assert_eq!(r["rolledBack"], true, "{r}");
    assert!(Arc::ptr_eq(&s.project, &before));
    assert_eq!(s.history.undo.len(), undo);
    assert!(!s.is_dirty());
}

#[test]
fn his_own_edit_during_a_turn_ends_its_step_and_cancel_keeps_his_edit() {
    let mut s = clean_demo();
    let undo = s.history.undo.len();
    s.execute("hyprcut.agent.begin", json!({"label": "x"})).unwrap();
    agent_edits(&mut s, 3);
    s.execute("markers.add", json!({"seconds": 9.0, "name": "his"})).unwrap();
    agent_edits(&mut s, 2);
    let r = s.execute("hyprcut.agent.end", json!({"cancel": true})).unwrap();
    assert_eq!(r["rolledBack"], false, "his edit is not taken back: {r}");
    assert_eq!(s.history.undo.len(), undo + 4, "the agent's first edits, his, then the agent's later two");
    let markers = s.execute("sequence.inspect", json!({})).unwrap()["markers"].clone();
    assert!(markers.as_array().unwrap().iter().any(|m| m["name"] == "his"));
}

#[test]
fn an_agent_call_after_the_film_changed_is_refused() {
    let mut s = clean_demo();
    s.execute("hyprcut.agent.begin", json!({"label": "x"})).unwrap();
    agent_edits(&mut s, 1);
    s.execute("file.openDemoProject", json!({"force": true})).unwrap();
    s.hyprcut_door = true;
    let e = s.execute("markers.add", json!({"seconds": 1.0})).unwrap_err().to_string();
    assert!(e.contains("film"), "{e}");
    s.hyprcut_door = false;
    let r = s.execute("hyprcut.agent.end", json!({})).unwrap();
    assert_eq!(r["filmChanged"], true, "{r}");
    s.hyprcut_door = true;
    s.execute("markers.add", json!({"seconds": 1.0})).unwrap();
}
