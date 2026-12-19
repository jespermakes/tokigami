//! A click on a caption in the Program monitor edits that caption (15 Dec 2026).
//!
//! Stock draws captions into the picture but does not know them there: with the Type tool a click
//! on a caption made a new, empty graphic text layer on top of it, and the Selection tool did
//! nothing. Jesper clicked a caption to fix a word three times and got three empty "Text" layers.
//! Here a click that lands on a shown caption (and on no graphic text) selects that caption, opens
//! its properties beside Effects ([`crate::hyprcut_layout::show_caption_editor`]) and puts the
//! cursor in its text box. Stock with the skin off. Two hooks, in `panels/graphics/overlay.rs`.

use egui::{Pos2, Rect};
use filmcraft_project::ClipId;
use serde_json::json;

use crate::FilmcraftApp;

/// The caption drawn at `p` in the picture `pic` (showing a `frame` sized output), topmost track
/// first, as the burn-in stacks them.
pub fn caption_at(app: &FilmcraftApp, pic: Rect, frame: (u32, u32), p: Pos2) -> Option<ClipId> {
    if !crate::hyprcut::enabled() || pic.width() <= 0.0 || pic.height() <= 0.0 {
        return None;
    }
    let seq = app.session.active_sequence()?;
    let (w, h) = (frame.0.max(1) as usize, frame.1.max(1) as usize);
    let fx = (p.x - pic.min.x) / pic.width() * w as f32;
    let fy = (p.y - pic.min.y) / pic.height() * h as f32;
    let t = app.session.playhead();
    // `sequence_overlays` composites the last track first, so the first track is on top
    seq.caption_tracks.iter().filter(|tr| tr.enabled).find_map(|tr| {
        let c = tr.caption_at(t)?;
        let o = filmcraft_captions::burn::render_caption(c, &tr.style, w, h)?;
        let inside = fx >= o.x as f32 && fx < (o.x + o.w as i32) as f32 && fy >= o.y as f32 && fy < (o.y + o.h as i32) as f32;
        inside.then_some(c.id)
    })
}

/// Select caption `id`, show its properties and focus its text box. Returns the command to run.
/// Since the 16 Dec merge the click arrives as a tool action with no `Ui`, and the text box is the
/// framework's field: the cursor is no longer put in it.
pub fn edit(app: &mut FilmcraftApp, id: ClipId) -> (String, serde_json::Value) {
    crate::hyprcut_layout::show_caption_editor(app);
    ("captions.select".into(), json!({"captions": [id.0]}))
}
