//! Tokigami (Jesper Makes fork, AG-06): an agent turn kept as a proposal shows on the timeline as
//! ghosts with Accept and Reject; Alt+A lands it as one undo step, Alt+R drops it and
//! leaves the film as it was.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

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

    /// An agent turn over the door (a cut through the clips at 1 s), ended as a proposal.
    fn proposal(&mut self) {
        self.exec("hyprcut.agent.begin", json!({"label": "Cut at one second"}));
        self.app().session.hyprcut_door = true;
        self.exec("sequence.addEdit", json!({"seconds": 1.0}));
        self.app().session.hyprcut_door = false;
        let r = self.exec("hyprcut.agent.end", json!({"preview": true}));
        assert_eq!(r["preview"], true, "{r}");
        self.frames(3);
    }

    fn key(&mut self, key: &str) {
        self.ok("ui.key", json!({"key": key}));
        self.frames(3);
    }

    fn film(&mut self) -> String {
        serde_json::to_string(&*self.app().session.project).unwrap()
    }
}

#[test]
fn a_proposal_shows_accept_and_reject_and_alt_r_leaves_the_film_as_it_was() {
    let mut d = Driver::demo();
    assert!(!d.has("timeline.ghost.accept"), "no band without a proposal");
    let before = d.film();
    let undo0 = d.app().session.history.undo.len();
    d.proposal();
    assert!(d.has("timeline.ghost.accept") && d.has("timeline.ghost.reject"), "the band holds Accept and Reject");
    assert_eq!(d.film(), before, "while it waits the film is the one from before");
    d.key("Alt+R");
    assert!(!d.has("timeline.ghost.reject"), "rejected: the band is gone");
    assert_eq!(d.film(), before, "and the film is byte for byte as it was");
    assert_eq!(d.app().session.history.undo.len(), undo0, "no undo step");
}

#[test]
fn alt_a_lands_the_proposal_as_one_undo_step() {
    let mut d = Driver::demo();
    let before = d.film();
    let undo0 = d.app().session.history.undo.len();
    d.proposal();
    d.key("Alt+A");
    assert!(!d.has("timeline.ghost.accept"), "accepted: the band is gone");
    assert_ne!(d.film(), before, "the cut landed");
    assert_eq!(d.app().session.history.undo.len(), undo0 + 1, "one undo step");
    d.exec("edit.undo", json!({}));
    d.frames(2);
    assert_eq!(d.film(), before, "one undo takes it all back");
}

#[test]
fn the_accept_button_lands_it_too() {
    let mut d = Driver::demo();
    let undo0 = d.app().session.history.undo.len();
    d.proposal();
    d.ok("ui.click", json!({"id": "timeline.ghost.accept"}));
    d.frames(3);
    assert!(!d.has("timeline.ghost.accept"));
    assert_eq!(d.app().session.history.undo.len(), undo0 + 1, "one undo step");
}
