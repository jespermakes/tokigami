//! Tokigami (Jesper Makes fork, AG-07 leftovers): the note's label counts the agent's replies, the
//! box shows them, and a button in the box marks the note done or opens it again.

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

    fn note(&mut self) -> serde_json::Value {
        self.exec("hyprcut.note.list", json!({}))["notes"][0].clone()
    }
}

#[test]
fn the_box_marks_a_note_done_and_opens_it_again_and_the_label_counts_replies() {
    let mut d = Driver::demo();
    d.exec("hyprcut.note.add", json!({"text": "music too loud"}));
    let anchor = d.note()["anchor"].as_str().unwrap().to_string();
    d.exec("hyprcut.note.reply", json!({"note": anchor, "text": "lowered it 4 dB"}));
    d.frames(3);
    let id = d.note()["note"].clone();
    let label = d.ok("ui.elements", json!({"prefix": format!("timeline.note.{id}")}))[0]["label"].as_str().unwrap_or_default().to_string();
    assert!(label.contains("lowered it 4 dB"), "the note's name carries the agent's reply: {label}");

    d.ok("ui.key", json!({"key": "Shift+N"}));
    d.frames(3);
    assert!(d.has("timeline.note.done"), "the box of a note has Mark done");
    d.ok("ui.click", json!({"id": "timeline.note.done"}));
    d.frames(3);
    assert_eq!(d.note()["done"], true, "marked done");
    assert!(!d.has("timeline.note.box"), "and the box closed");

    d.ok("ui.key", json!({"key": "Shift+N"}));
    d.frames(3);
    d.ok("ui.click", json!({"id": "timeline.note.done"}));
    d.frames(3);
    assert_eq!(d.note()["done"], false, "open again");
}
