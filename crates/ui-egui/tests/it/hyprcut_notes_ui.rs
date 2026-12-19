//! Tokigami (Jesper Makes fork): the Story row in the Project panel, by keyboard and pointer.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        filmcraft_ui_egui::hyprcut::enable();
        let (harness, tx) = launch(demo_session(), builder());
        start(Driver { harness, tx })
    }

    fn widget(&mut self, id: &str) -> String {
        let all = self.ok("ui.elements", json!({"prefix": id}));
        let found = all.as_array().into_iter().flatten().find(|e| e["id"] == id).cloned();
        found.and_then(|e| e["widgetId"].as_str().map(str::to_string)).unwrap_or_else(|| panic!("no widget {id}"))
    }

    fn notes(&mut self) -> String {
        self.app().session.project.notes.clone()
    }
}

/// Tab-reachable Story button: Enter opens the text with the caret in it, typing lands in the film
/// as one undo step, and the button closes it again.
#[test]
fn the_story_row_opens_by_keyboard_and_typing_is_one_undo_step() {
    let mut d = Driver::demo();
    d.frames(3);
    assert!(d.has("project.story"), "the Story row is in the Project panel");
    assert!(!d.has("project.story.text"), "closed at first");

    let button = d.widget("project.story");
    d.ok("ui.focus", json!({"id": button}));
    d.frames(2);
    d.ok("ui.key", json!({"key": "Enter"}));
    d.frames(3);
    assert!(d.has("project.story.text"), "Enter opens the text");

    let undo0 = d.app().session.history.undo.len();
    d.ok("ui.type", json!({"text": "For: the door"}));
    d.frames(2);
    d.ok("ui.key", json!({"key": "Enter"}));
    d.ok("ui.type", json!({"text": "Open: music"}));
    d.frames(3);
    assert_eq!(d.notes(), "For: the door\nOpen: music", "the caret was in the text: typing lands in the film");
    assert_eq!(d.app().session.history.undo.len(), undo0 + 1, "one typing run is one undo step");

    d.click("project.story");
    d.frames(3);
    assert!(!d.has("project.story.text"), "the button closes it");
    d.exec("edit.undo", json!({}));
    d.frames(2);
    assert!(d.notes().is_empty(), "undo takes the run back");
}

/// What an agent writes shows in the open row.
#[test]
fn notes_written_by_command_show_in_the_row() {
    let mut d = Driver::demo();
    d.frames(3);
    d.exec("hyprcut.notes.set", json!({"text": "For: makers starting out"}));
    d.click("project.story");
    d.frames(3);
    let value = d.ok("ui.elements", json!({"prefix": "project.story.text"}));
    assert_eq!(value[0]["value"], json!("For: makers starting out"), "the text shows the film's notes");
}
