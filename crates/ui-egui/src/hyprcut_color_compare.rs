//! The colour page's before/after line: the same frame without any grade to the left of a line he
//! drags, the graded frame to the right.
//!
//! No hook in upstream files. The frame server renders whatever film state it is handed, so the
//! "before" picture is the current frame of a copy of the film in which every Color Grading effect
//! of the sequence is switched off. The copy is made once per change of the film and is never
//! written anywhere. The frame is asked for under its own cache key, live (render previews hold the
//! graded picture). The line shows while playback stands still and the picture is at Fit.

use std::sync::{Arc, Mutex, PoisonError};

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{ItemId, Project};

use crate::FilmcraftApp;
use crate::frames::{FrameKey, Target};
use crate::hyprcut::Tokens;

const EFFECT: &str = "lumetri";
/// Mixed into the film's revision, so a "before" frame never shares a cache key with a real one.
const BEFORE: u64 = 0x4859_5052_4245_464f;
/// How far one arrow key moves the line.
const STEP: f32 = 0.05;

/// The film without grades, as last built: (film revision, sequence, copy).
static UNGRADED: Mutex<Option<(u64, ItemId, Arc<Project>)>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct View {
    on: bool,
    /// Where the line stands across the picture, 0 (all after) to 1 (all before).
    at: f32,
}

fn view_key() -> egui::Id {
    egui::Id::unique("hyprcut-color-compare")
}

/// `project` with every Color Grading effect of `seq` switched off.
fn without_grades(project: &Arc<Project>, seq: ItemId) -> Arc<Project> {
    let mut copy = Project::clone(project);
    if let Some(q) = copy.sequence_mut(seq) {
        for it in q.video_tracks.iter_mut().flat_map(|track| track.items.iter_mut()) {
            for e in it.effects.iter_mut().filter(|e| e.effect == EFFECT) {
                e.enabled = false;
            }
        }
    }
    Arc::new(copy)
}

fn ungraded(app: &FilmcraftApp, seq: ItemId) -> Arc<Project> {
    let mut cache = UNGRADED.lock().unwrap_or_else(PoisonError::into_inner);
    let revision = app.session.revision;
    match &*cache {
        Some((r, s, copy)) if *r == revision && *s == seq => copy.clone(),
        _ => {
            let copy = without_grades(&app.session.project, seq);
            *cache = Some((revision, seq, copy.clone()));
            copy
        }
    }
}

/// Draws the before/after button in the corner of `tile` and, when it is on, the "before" picture
/// and the line over the Program monitor's picture. Call after the monitor has drawn.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, tile: Rect, graded: bool) {
    let t = crate::hyprcut::tokens();
    let mut view: View = ui.data(|d| d.get_temp(view_key())).unwrap_or(View { on: false, at: 0.5 });
    let button = Rect::from_min_size(tile.min + vec2(8.0, 8.0), vec2(118.0, 22.0));
    if toggle(app, ui, &t, button, view.on) {
        view.on = !view.on;
    }
    let still = !app.playback.playing;
    let fit = app.ui.program.zoom.is_none();
    if view.on && still && fit && graded {
        line(app, ui, &t, &mut view);
    } else if view.on && still {
        // say why there is no line, instead of showing the graded picture as if it were both
        let why = if !graded { tl!("no grade on this shot yet") } else { tl!("set the picture to Fit to compare") };
        ui.painter().text(pos2(button.max.x + 10.0, button.center().y), Align2::LEFT_CENTER, why, Tokens::ui(11.0), t.text_dim);
    }
    ui.data_mut(|d| d.insert_temp(view_key(), view));
}

fn toggle(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect, on: bool) -> bool {
    let label = tl!("before / after");
    let resp = crate::hyprcut_widgets::accessible_name(ui.interact(rect, egui::Id::unique("hyprcut-color-compare-toggle"), Sense::click()), label);
    app.auto.add("color.compare", rect, label);
    let fill = if on {
        t.pill_active_bg
    } else if resp.hovered() {
        t.hover
    } else {
        t.control_surface
    };
    let p = ui.painter();
    p.rect_filled(rect, 4.0, fill);
    if on {
        p.rect_stroke(rect, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, 4.0, Stroke::new(1.0, t.focus), StrokeKind::Outside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, Tokens::ui(12.0), if on { t.text } else { t.text_dim });
    resp.clicked()
}

fn line(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, view: &mut View) {
    let Some(seq) = app.session.state.active_sequence else { return };
    let Some(pic) = app.auto.find_current("program.picture").map(|e| Rect::from_min_size(pos2(e.rect[0], e.rect[1]), vec2(e.rect[2], e.rect[3]))) else {
        return;
    };
    let Some(width) = app.session.active_sequence().map(|q| q.settings.width as f32) else { return };
    if pic.width() < 40.0 || pic.height() < 40.0 || width < 1.0 {
        return;
    }
    let ctx = ui.ctx().clone();

    // the handle first, so the picture drawn this frame is already at the new place
    let x = pic.min.x + pic.width() * view.at;
    let grip = Rect::from_center_size(pos2(x, pic.center().y), vec2(18.0, pic.height()));
    let label = tl!("Before and after line");
    let resp = crate::hyprcut_widgets::accessible_name(ui.interact(grip, egui::Id::unique("hyprcut-color-compare-line"), Sense::click_and_drag()), label);
    app.auto.add("color.compare.line", grip, label);
    if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        view.at = ((pos.x - pic.min.x) / pic.width()).clamp(0.0, 1.0);
    }
    if resp.double_clicked() {
        view.at = 0.5;
    }
    if resp.clicked() {
        resp.request_focus();
    }
    if resp.has_focus() {
        let step = ui.input_mut(|i| {
            let right = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
            let left = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
            (right as i8 - left as i8) as f32
        });
        view.at = (view.at + step * STEP).clamp(0.0, 1.0);
    }
    if resp.hovered() || resp.dragged() {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let x = pic.min.x + pic.width() * view.at;

    // the frame without grades, at about the size the picture has on screen
    let rate = app.session.sequence_rate();
    let frame = rate.frame_at(app.session.playhead());
    let wanted = pic.width() * ctx.pixels_per_point() / width;
    let scale = [0.25, 0.5, 1.0].into_iter().find(|s| *s >= wanted).unwrap_or(1.0);
    let key = FrameKey { target: Target::SequenceLive(seq), frame, size: (scale * 1000.0) as u32, revision: app.session.revision ^ BEFORE, draft: false };
    let project = ungraded(app, seq);
    app.frames.request_in_view(key, rate.tick_of(frame), scale, &project, 7);
    let before = app.frames.get(&key).map(|img| app.texture_for(&ctx, "hyprcut-color-before", key, &img));

    let p = ui.painter().with_clip_rect(pic.intersect(ui.clip_rect()));
    let left = Rect::from_min_max(pic.min, pos2(x, pic.max.y));
    match before {
        Some(texture) if left.width() >= 1.0 => {
            p.image(texture, left, Rect::from_min_max(pos2(0.0, 0.0), pos2(view.at, 1.0)), Color32::WHITE);
        }
        Some(_) => {}
        // still rendering: say so on that side, the graded picture must not pass for "before"
        None => {
            p.rect_filled(left, 0.0, Color32::from_black_alpha(150));
            p.text(left.center(), Align2::CENTER_CENTER, "…", Tokens::ui(16.0), Color32::WHITE);
        }
    }
    p.line_segment([pos2(x, pic.min.y), pos2(x, pic.max.y)], Stroke::new(3.0, Color32::from_black_alpha(160)));
    p.line_segment([pos2(x, pic.min.y), pos2(x, pic.max.y)], Stroke::new(1.5, Color32::WHITE));
    let knob = pos2(x, pic.center().y);
    p.circle_filled(knob, 9.0, Color32::WHITE);
    p.circle_stroke(knob, 9.0, Stroke::new(2.0, if resp.has_focus() { t.focus } else { Color32::from_black_alpha(200) }));
    for (text, anchor, at, room) in [
        (tl!("before"), Align2::LEFT_TOP, pic.min + vec2(8.0, 8.0), left.width()),
        (tl!("after"), Align2::RIGHT_TOP, pos2(pic.max.x - 8.0, pic.min.y + 8.0), pic.max.x - x),
    ] {
        if room < 70.0 {
            continue;
        }
        let galley = p.layout_no_wrap(text.to_string(), Tokens::ui(11.0), Color32::WHITE);
        let r = anchor.anchor_size(at, galley.size() + vec2(12.0, 6.0));
        p.rect_filled(r, 3.0, Color32::from_black_alpha(180));
        p.galley(r.min + vec2(6.0, 3.0), galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_copy_has_every_grade_off_and_the_film_itself_is_untouched() {
        let mut s = filmcraft_engine::Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let seq = s.state.active_sequence.unwrap();
        let clips: Vec<u64> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|c| c.id.0).collect();
        s.execute("effects.apply", json!({"clips": clips, "effect": EFFECT})).unwrap();
        s.execute("effects.apply", json!({"clips": [clips[0]], "effect": "gaussian_blur"})).unwrap();

        let copy = without_grades(&s.project, seq);
        let states = |p: &Project| -> Vec<(String, bool)> {
            p.sequence(seq).unwrap().video_tracks[0].items.iter().flat_map(|it| it.effects.iter().map(|e| (e.effect.clone(), e.enabled))).collect()
        };
        assert!(states(&copy).iter().filter(|(e, _)| e == EFFECT).all(|(_, on)| !on), "every grade is off in the copy");
        assert!(states(&copy).iter().any(|(e, on)| e == "gaussian_blur" && *on), "other effects stay on");
        assert!(states(&s.project).iter().filter(|(e, _)| e == EFFECT).all(|(_, on)| *on), "the film keeps its grades");
    }
}
