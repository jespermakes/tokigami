//! Tokigami (Jesper Makes fork, AG-13): a clip with alternative takes shows a mark with an accessible
//! name, and Alt+T swaps the selected clip to its next take in the same slot, one undo step.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::{Value, json};

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        filmcraft_ui_egui::hyprcut::enable();
        let (harness, tx) = launch(demo_session(), builder());
        let mut d = start(Driver { harness, tx });
        d.ok("ui.set", json!({"focused": "Timeline"}));
        d.frames(3);
        d
    }

    fn key(&mut self, key: &str) {
        self.ok("ui.key", json!({"key": key}));
        self.frames(3);
    }

    /// The second clip on V1, with one take two seconds further into its file.
    fn clip_with_a_take(&mut self) -> (u64, i64, i64, i64) {
        let it = self.app().session.active_sequence().unwrap().video_tracks[0].items[1].clone();
        self.exec("hyprcut.alt.add", json!({"clip": it.id.0, "in": it.source_in.0 + 2 * 254_016_000_000_i64, "why": "the steadier one"}));
        self.frames(3);
        (it.id.0, it.start.0, it.duration.0, it.source_in.0)
    }

    fn clip(&mut self, id: u64) -> Value {
        self.exec("hyprcut.alt.list", json!({"clip": id}))
    }
}

#[test]
fn a_clip_with_takes_shows_a_named_mark_and_alt_t_swaps_it_in_place() {
    let mut d = Driver::demo();
    let (id, start, duration, source_in) = d.clip_with_a_take();
    let mark = format!("timeline.alt.{id}");
    assert!(d.has(&mark), "the clip shows its mark");
    let tree = d.ok("ui.accessTree", json!({}));
    let want = format!("Alternative takes on c{id}: 1");
    let named = tree["nodes"].as_array().into_iter().flatten().any(|n| n["role"] == "Button" && n["name"].as_str().is_some_and(|s| s.starts_with(&want)));
    assert!(named, "the mark is a button whose name starts with what it is ({want})");

    d.exec("timeline.select", json!({"clips": [id]}));
    d.frames(2);
    let undo0 = d.app().session.history.undo.len();
    d.key("Alt+T");
    let now = d.app().session.active_sequence().unwrap().find_item(filmcraft_project::ClipId(id)).unwrap().1.clone();
    assert_eq!((now.start.0, now.duration.0), (start, duration), "the slot stays");
    assert!(now.source_in.0 > source_in, "Alt+T put the next take in");
    assert_eq!(d.app().session.history.undo.len(), undo0 + 1, "one undo step");
    assert_eq!(d.clip(id)["now"]["why"], json!("the steadier one"));

    d.exec("edit.undo", json!({}));
    d.frames(2);
    let back = d.app().session.active_sequence().unwrap().find_item(filmcraft_project::ClipId(id)).unwrap().1.clone();
    assert_eq!(back.source_in.0, source_in, "undo brings the first take back");
}
