//! Tokigami (Jesper Makes fork): Shift+N opens a comment box at the playhead; Enter leaves a note
//! there for the agent as one undo step, Escape adds nothing.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        filmcraft_ui_egui::hyprcut::enable();
        let (harness, tx) = launch(demo_session(), builder());
        let mut d = start(Driver { harness, tx });
        let at = d.app().session.sequence_rate().tick_of(40);
        d.exec("playhead.set", json!({"time": at.0}));
        d.ok("ui.set", json!({"focused": "Timeline"}));
        d.frames(3);
        d
    }

    fn key(&mut self, key: &str) {
        self.ok("ui.key", json!({"key": key}));
        self.frames(3);
    }

    fn notes(&mut self) -> Vec<serde_json::Value> {
        self.exec("hyprcut.note.list", json!({}))["notes"].as_array().unwrap().clone()
    }
}

#[test]
fn shift_n_opens_the_box_at_the_playhead_and_enter_leaves_one_note_there() {
    let mut d = Driver::demo();
    assert!(!d.has("timeline.note.box"), "closed at first");
    d.key("Shift+N");
    assert!(d.has("timeline.note.box"), "Shift+N opens the comment box");

    let undo0 = d.app().session.history.undo.len();
    d.ok("ui.type", json!({"text": "lose the drone"}));
    d.frames(2);
    assert!(d.notes().is_empty(), "typing adds nothing yet");
    let value = d.ok("ui.elements", json!({"prefix": "timeline.note.box"}));
    assert_eq!(value[0]["value"], json!("lose the drone"), "the caret was in the box: the typing landed there");
    d.key("Enter");
    assert!(!d.has("timeline.note.box"), "Enter closes the box");
    let notes = d.notes();
    assert_eq!(notes.len(), 1, "one note");
    assert_eq!(notes[0]["text"], json!("lose the drone"));
    assert_eq!(notes[0]["at"].as_f64(), Some(d.app().session.playhead().seconds()), "at the playhead");
    assert_eq!(d.app().session.history.undo.len(), undo0 + 1, "one undo step");
    assert!(d.has(&format!("timeline.note.{}", notes[0]["note"])), "the note shows on the timeline");
    // the keyboard is back with the panels: the key works again, and opens the note just made
    d.key("Shift+N");
    let value = d.ok("ui.elements", json!({"prefix": "timeline.note.box"}));
    assert_eq!(value[0]["value"], json!("lose the drone"), "Shift+N on the note opens it");
    d.key("Escape");

    d.exec("edit.undo", json!({}));
    d.frames(2);
    assert!(d.notes().is_empty(), "undo takes it away");
}

#[test]
fn escape_closes_the_box_and_adds_nothing() {
    let mut d = Driver::demo();
    let undo0 = d.app().session.history.undo.len();
    d.key("Shift+N");
    d.ok("ui.type", json!({"text": "never mind"}));
    d.frames(2);
    d.key("Escape");
    assert!(!d.has("timeline.note.box"), "Escape closes the box");
    assert!(d.notes().is_empty(), "no note");
    assert_eq!(d.app().session.history.undo.len(), undo0, "no undo step");
}

#[test]
fn shift_n_on_a_note_opens_it_and_an_emptied_box_deletes_it() {
    let mut d = Driver::demo();
    d.exec("hyprcut.note.add", json!({"text": "music too loud"}));
    d.frames(2);
    d.key("Shift+N");
    let value = d.ok("ui.elements", json!({"prefix": "timeline.note.box"}));
    assert_eq!(value[0]["value"], json!("music too loud"), "the box holds the note");
    d.key("Escape");
    assert_eq!(d.notes().len(), 1, "Escape leaves it as it was");

    d.key("Shift+N");
    d.key("Ctrl+A");
    d.key("Backspace");
    d.key("Enter");
    assert!(d.notes().is_empty(), "an emptied box deletes the note");
}
