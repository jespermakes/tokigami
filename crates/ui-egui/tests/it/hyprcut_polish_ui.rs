//! Tokigami (Jesper Makes fork): the polish batch of 19 Dec 2026, through the real panels.

use crate::support::{Drive, builder, demo_session, driver, launch, start};

driver!(Driver);

/// Under the skin the Settings window leaves out the rows that do nothing (an audio editor's
/// render folder, another company's encoder queue) and keeps the ones the app reads.
#[test]
fn hyprcut_settings_show_only_rows_that_do_something() {
    filmcraft_ui_egui::hyprcut::enable();
    let (harness, tx) = launch(demo_session(), builder());
    let mut d = start(Driver { harness, tx });
    d.menu("app.settings.audio");
    assert!(d.has("settings.audio.scrubAudio"), "a wired row is drawn");
    assert!(!d.has("settings.audio.sumToMonoInSource"), "an unwired row is not");
    assert!(!d.has("settings.audio.editInAuditionLocation"), "nor a group of only unwired rows");
    d.menu("app.settings.audioHardware");
    assert!(d.has("settings.audioHardware.defaultInput"), "the microphone Record uses stays, though the schema calls it unwired");
    d.menu("app.settings.playback");
    assert!(!d.has("settings.playback.pauseEncoderQueue"));
}
