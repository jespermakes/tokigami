//! An agent turn kept aside as a proposal (AG-06): reject leaves the film byte for byte as it was,
//! accept lands exactly what the turn made, as one undo step, and a proposal never lands on a film
//! that changed since it was made.

use std::sync::Arc;

use serde_json::json;

use crate::Session;
use crate::hyprcut_ghost::Change;

fn clean_demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.saved_revision = s.revision;
    s
}

/// The film as a file would hold it.
fn bytes(s: &Session) -> String {
    serde_json::to_string(&*s.project).unwrap()
}

/// What the agent does over the door: a cut through the clips at 1 s, and two markers.
fn agent_turn(s: &mut Session) {
    s.execute("hyprcut.agent.begin", json!({"label": "Cut and mark"})).unwrap();
    s.hyprcut_door = true;
    s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
    s.execute("markers.add", json!({"seconds": 0.5, "name": "a"})).unwrap();
    s.execute("markers.add", json!({"seconds": 1.5, "name": "b"})).unwrap();
    s.hyprcut_door = false;
}

#[test]
fn a_rejected_proposal_leaves_the_film_byte_for_byte_as_it_was() {
    let mut s = clean_demo();
    let (before, undo, journal) = (bytes(&s), s.history.undo.len(), s.journal.len());
    agent_turn(&mut s);
    assert_ne!(bytes(&s), before, "the premise: the turn changed the film while it ran");
    let r = s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    assert_eq!(r["preview"], true, "{r}");
    assert_eq!(bytes(&s), before, "while the proposal waits, the film is the one from before");
    s.execute("hyprcut.agent.reject", json!({})).unwrap();
    assert_eq!(bytes(&s), before, "rejected: the film is untouched");
    assert!(!s.is_dirty(), "and still clean");
    assert_eq!(s.history.undo.len(), undo, "no undo step");
    let steps: Vec<_> = s.journal[journal..].iter().map(|(id, _)| id.as_str()).filter(|id| !id.starts_with("hyprcut.agent.")).collect();
    assert!(steps.is_empty(), "none of the turn's steps stay in the journal: {steps:?}");
}

#[test]
fn accepting_lands_what_the_turn_made_as_one_undo_step() {
    let mut direct = clean_demo();
    agent_turn(&mut direct);
    direct.execute("hyprcut.agent.end", json!({})).unwrap();

    let mut s = clean_demo();
    let (before, undo) = (Arc::clone(&s.project), s.history.undo.len());
    agent_turn(&mut s);
    s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    let r = s.execute("hyprcut.agent.accept", json!({})).unwrap();
    assert_eq!(r["accepted"], true, "{r}");
    assert!(*s.project == *direct.project, "accept gives the film the turn made, as landing it directly does");
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    assert!(s.history.undo.last().is_some_and(|u| u.0.contains("Cut and mark")), "named after the request");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(*s.project == *before, "one Ctrl+Z gives the film from before the turn");
}

#[test]
fn the_proposal_says_what_it_does_to_each_clip() {
    let mut s = clean_demo();
    agent_turn(&mut s);
    s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    let r = s.execute("hyprcut.agent.preview", json!({})).unwrap();
    assert_eq!(r["waiting"], true, "{r}");
    let changes: Vec<&str> = r["ghosts"].as_array().unwrap().iter().filter_map(|g| g["change"].as_str()).collect();
    assert!(changes.contains(&Change::Cut.key()), "a cut through a clip shows as a cut: {changes:?}");
    assert!(!changes.contains(&Change::Trimmed.key()) && !changes.contains(&Change::Added.key()), "not as a trim plus a new clip: {changes:?}");
    assert_eq!(r["counts"]["markersAdded"], 2, "{r}");
    assert!(r["counts"]["removed"] == 0, "a cut removes nothing: {r}");
}

#[test]
fn a_proposal_does_not_land_on_a_film_that_changed_since() {
    let mut s = clean_demo();
    agent_turn(&mut s);
    s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    s.execute("markers.add", json!({"seconds": 3.0, "name": "his"})).unwrap();
    let his = bytes(&s);
    let e = s.execute("hyprcut.agent.accept", json!({})).unwrap_err().to_string();
    assert!(e.contains("changed"), "{e}");
    assert_eq!(bytes(&s), his, "a refused accept leaves his film as it is");
    let r = s.execute("hyprcut.agent.reject", json!({})).unwrap();
    assert!(r["stale"].is_string(), "the reject says why it could not land: {r}");
    assert_eq!(s.execute("hyprcut.agent.preview", json!({})).unwrap()["waiting"], false);
}

#[test]
fn a_new_request_waits_until_the_proposal_is_settled() {
    let mut s = clean_demo();
    agent_turn(&mut s);
    s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    assert!(s.execute("hyprcut.agent.begin", json!({"label": "more"})).is_err(), "begin refuses while a proposal waits");
    s.execute("hyprcut.agent.reject", json!({})).unwrap();
    s.execute("hyprcut.agent.begin", json!({"label": "more"})).unwrap();
}

#[test]
fn a_turn_that_changed_nothing_lands_no_proposal() {
    let mut s = clean_demo();
    s.execute("hyprcut.agent.begin", json!({"label": "look only"})).unwrap();
    let r = s.execute("hyprcut.agent.end", json!({"preview": true})).unwrap();
    assert_ne!(r["preview"], true, "nothing to accept or reject: {r}");
    assert_eq!(s.execute("hyprcut.agent.preview", json!({})).unwrap()["waiting"], false);
}

#[test]
fn accept_and_reject_have_keys_of_their_own() {
    let mut s = Session::default();
    for (keys, id) in [("Alt+A", "hyprcut.agent.accept"), ("Alt+R", "hyprcut.agent.reject")] {
        let r = s.execute("shortcuts.resolve", json!({"keys": keys})).unwrap();
        assert!(r.to_string().contains(id), "{keys} runs {id}: {r}");
        let r = s.execute("shortcuts.resolve", json!({"keys": keys, "panel": "Timeline"})).unwrap();
        assert!(r.to_string().contains(id), "{keys} runs {id} with the timeline focused: {r}");
    }
}
