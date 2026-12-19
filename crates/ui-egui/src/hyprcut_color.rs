//! Colour grading within reach (Jesper, 14 Dec 2026: "the right panel is hidden too much").
//!
//! Stock asks for three things before a slider shows: the Color workspace, a selected clip, and a
//! press on "Add Color Grading to clip". Here:
//!
//! - the top bar has a `Color` tab between Edit and Export (`hyprcut_tabs`). It opens the Color workspace; Edit goes
//!   back to the workspace he came from;
//! - with nothing selected the panel grades the clip under the playhead (the topmost video track
//!   that shows one);
//! - the sliders are there at once. A clip with no grade shows a neutral one, and the first change
//!   adds the effect, so looking at a clip never changes the film.
//!
//! Hooks: the Color tab in `hyprcut_tabs`, three lines in `panels/lumetri.rs`. Stock with the skin off.

use filmcraft_project::{ClipId, EffectInstance, TrackItem};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::Mode;

/// The built-in workspace the tab opens.
const WORKSPACE: &str = "Color";
/// The id of the Color Grading effect.
const EFFECT: &str = "lumetri";

fn came_from() -> egui::Id {
    egui::Id::unique("hyprcut-color-came-from")
}

/// Whether the Color tab is the one in use.
pub fn on(app: &FilmcraftApp) -> bool {
    crate::hyprcut::enabled() && app.ui.mode == Mode::Edit && app.ui.workspace == WORKSPACE && !crate::hyprcut_record::on(app)
}

/// Whether the colour page's bench already holds this section of the stock Color Grading panel, so
/// the panel beside the picture leaves it out. Two copies of one slider also share an egui id, and
/// the copy drawn first then does not drag (Jesper, 14 Dec 2026).
pub fn on_bench(app: &FilmcraftApp, section: &str) -> bool {
    on(app) && matches!(section, "basic" | "curves" | "wheels")
}

/// Whether the tab for `mode` is drawn as the one in use: Edit hands that over while Color is open.
pub fn tab_active(app: &FilmcraftApp, mode: Mode) -> bool {
    app.ui.mode == mode && !(mode == Mode::Edit && (on(app) || crate::hyprcut_record::on(app)))
}

/// A mode tab was pressed: Edit, pressed from Color, returns to the workspace Color was opened from.
pub fn mode_pressed(app: &mut FilmcraftApp, ctx: &egui::Context, mode: Mode) {
    crate::hyprcut_record::set_open(app, false); // any mode tab leaves the Record page
    if mode != Mode::Edit || !on(app) {
        return;
    }
    let back = ctx.data(|d| d.get_temp::<String>(came_from())).unwrap_or_else(|| crate::hyprcut_layout::NAME.to_string());
    app.set_workspace(&back);
}

/// Opens the colour page from the top bar's Color tab (`hyprcut_tabs`): the Color workspace in
/// Edit, remembering the workspace it came from for Edit to go back to.
pub fn open(app: &mut FilmcraftApp, ctx: &egui::Context) {
    crate::hyprcut_record::set_open(app, false);
    if app.ui.workspace != WORKSPACE {
        let from = app.ui.workspace.clone();
        ctx.data_mut(|d| d.insert_temp(came_from(), from));
    }
    app.set_mode(Mode::Edit);
    app.set_workspace(WORKSPACE);
}

/// The clip the panel grades when none is selected: under the playhead, on the topmost video track
/// that is switched on and has a clip there.
pub fn under_playhead(app: &FilmcraftApp) -> Option<(ClipId, TrackItem)> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    let seq = app.session.active_sequence()?;
    let at = app.session.playhead();
    seq.video_tracks.iter().rev().filter(|track| track.enabled).find_map(|track| track.item_at(at)).map(|it| (it.id, it.clone()))
}

/// For a clip with no grade yet: the place in its effect list the panel pretends one sits at (one
/// past the end, so nothing real is read or written through it).
pub fn pending_index(it: &TrackItem) -> Option<usize> {
    (crate::hyprcut::enabled() && filmcraft_project::find_effect(EFFECT).is_some()).then_some(it.effects.len())
}

/// The neutral grade the panel shows for such a clip.
pub fn neutral() -> Option<EffectInstance> {
    filmcraft_project::find_effect(EFFECT).map(filmcraft_project::EffectDef::instance)
}

/// Before one change of a grade control runs: when the clip has no grade yet, add it and answer
/// where it landed; otherwise `idx` as given.
pub fn grade_index(app: &mut FilmcraftApp, clip: ClipId, idx: usize) -> usize {
    let mut probe = [json!({"effect": idx})];
    add_before_first_change(app, clip, &mut probe);
    probe[0]["effect"].as_u64().map_or(idx, |i| i as usize)
}

/// Before the panel's changes run: when the clip has no grade yet and something was changed, add
/// the effect and point the changes at where it landed.
pub fn add_before_first_change(app: &mut FilmcraftApp, clip: ClipId, actions: &mut [Value]) {
    if actions.is_empty() {
        return;
    }
    let place = |app: &FilmcraftApp| {
        app.session.active_sequence().and_then(|seq| seq.find_item(clip)).and_then(|(_, it)| it.effects.iter().position(|e| e.effect == EFFECT))
    };
    if place(app).is_some() {
        return;
    }
    if let Err(error) = app.session.execute("effects.apply", json!({"clips": [clip.0], "effect": EFFECT})) {
        app.ui.status = error.to_string();
        return;
    }
    if let Some(index) = place(app) {
        for action in actions {
            action["effect"] = json!(index);
        }
    }
}
