//! Tokigami: how one making step looks on the Start page (Jesper Makes fork, 17 Dec 2026).
//!
//! Each step carries its own icon, drawn in code cell by cell in the pixel style of the 時 seal
//! (no icon font, no outside file: AGENTS.md rule 24), in the theme's accent. A tile reads, top to
//! bottom: the icon and the step's name, its promise (the copy table, `Step::line`), "learn more"
//! to its page on tokigami.org (`hyprcut.site.open`), and a footer with the state on the left and
//! the one action on the right. The agent is one wide bar under the steps, in the same parts.

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::hyprcut_workflow::{State, Step};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// Cells on a side of an icon.
const CELLS: usize = 12;

/// The icons, `#` a lit cell. Drawn for this file (rule 24: our own work).
fn cells(step: Step) -> [&'static str; CELLS] {
    match step {
        // a microphone on its stand
        Step::Record => [
            "....####....",
            "...######...",
            "...######...",
            "...######...",
            "...######...",
            "...######...",
            ".#..####..#.",
            ".#........#.",
            "..#......#..",
            "...######...",
            ".....##.....",
            "...######...",
        ],
        // a waveform, cut clean through the middle
        Step::VoCut => [
            "............",
            "....#...#...",
            "....#...#.#.",
            "..#.##..#.#.",
            "..#.##..###.",
            "####.#..####",
            "####.#..####",
            "..#.##..###.",
            "..#.##..#.#.",
            "....#...#.#.",
            "....#...#...",
            "............",
        ],
        // three clips laid on tracks, a first cut
        Step::RoughCut => [
            "............",
            "............",
            "#####.####..",
            "#####.####..",
            "............",
            "..#######.##",
            "..#######.##",
            "............",
            "###.######..",
            "###.######..",
            "............",
            "............",
        ],
        // a frame with the play mark in it
        Step::Edit => [
            "############",
            "#..........#",
            "#..#.......#",
            "#..##......#",
            "#..###.....#",
            "#..####....#",
            "#..###.....#",
            "#..##......#",
            "#..#.......#",
            "#..........#",
            "############",
            "............",
        ],
        // a prompt, waiting for a job
        Step::Agent => [
            "............",
            "............",
            ".##.........",
            "..##........",
            "...##.......",
            "....##......",
            "...##.......",
            "..##........",
            ".##...######",
            "............",
            "............",
            "............",
        ],
    }
}

/// Draws `step`'s icon `side` points square at `min`, in `colour`: lit cells side by side in one
/// rect, one mesh, so no seams (as the seal is drawn).
pub fn icon(p: &egui::Painter, step: Step, min: Pos2, side: f32, colour: Color32) {
    let u = side / CELLS as f32;
    let mut mesh = egui::Mesh::default();
    for (y, row) in cells(step).iter().enumerate() {
        let row = row.as_bytes();
        let mut x = 0;
        while x < CELLS {
            if row.get(x) != Some(&b'#') {
                x += 1;
                continue;
            }
            let from = x;
            while x < CELLS && row.get(x) == Some(&b'#') {
                x += 1;
            }
            let r = Rect::from_min_max(pos2(min.x + from as f32 * u, min.y + y as f32 * u), pos2(min.x + x as f32 * u, min.y + (y + 1) as f32 * u));
            mesh.add_colored_rect(r, colour);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The font of a step's promise, and its size: what `card_height` measures with.
pub fn promise_font() -> egui::FontId {
    Tokens::ui(13.0)
}

/// How tall a step tile is when its promise (or a state's detail) runs `text_h` high.
pub fn card_height(text_h: f32) -> f32 {
    // padding, the icon row (learn more on its right), gap, the promise, gap, the footer, padding
    14.0 + 40.0 + 10.0 + text_h + 12.0 + 18.0 + 14.0
}

/// The agent's bar.
pub const AGENT_H: f32 = 60.0;

/// What one tile shows.
pub struct Tile<'a> {
    pub step: Step,
    /// The tile's number key, 1 to 5.
    pub key: &'a str,
    pub name: &'a str,
    /// The promise, or what the state names in its place.
    pub line: &'a str,
    pub state: State,
    pub state_word: &'a str,
    pub action: &'a str,
    pub hot: bool,
    pub focused: bool,
}

/// The colour of a state, and whether its dot is filled (hollow when it does not work yet, so
/// colour is not the only sign).
fn state_look(st: State) -> (Color32, bool) {
    let pal = crate::hyprcut::palette();
    match st {
        State::Ready => (pal.voice, true),
        State::NeedsAgent | State::NeedsClaude | State::Missing | State::NeedsUpdate | State::NeedsNewerEditor | State::Broken | State::InstallFailed => {
            (pal.warn, true)
        }
        // not a fault: a new user simply has no film yet, or no script
        State::NeedsFilm | State::NeedsScript | State::Installing | State::WithAgent => (pal.soft, true),
        State::NotInstalled | State::Checking => (pal.dim, false),
    }
}

/// Paints one tile in `r`, with its "learn more" link to the step's page on tokigami.org.
pub fn paint(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, r: Rect, t: &Tile) {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let agent = t.step == Step::Agent;
    let ready = t.state == State::Ready;
    // the ground: the agent's bar carries a red tint and edge, the part a plain editor does not have
    if agent {
        p.rect_filled(r, 0.0, pal.accent.gamma_multiply(0.08));
        p.rect_stroke(r, 0.0, Stroke::new(if t.hot { 2.0 } else { 1.0 }, pal.accent), StrokeKind::Inside);
    } else {
        p.rect_filled(r, 0.0, pal.tile);
        p.rect_stroke(r, 0.0, Stroke::new(1.0, if t.hot { pal.accent } else { pal.raise }), StrokeKind::Inside);
        // a ready step wears the accent along its top; one that waits, a quiet rule
        let top = [r.left_top() + vec2(0.0, 1.5), r.right_top() + vec2(0.0, 1.5)];
        p.line_segment(top, Stroke::new(3.0, if ready { pal.accent } else { pal.raise }));
    }
    if t.focused {
        p.rect_stroke(r.expand(3.0), 0.0, Stroke::new(1.0, pal.text), StrokeKind::Outside);
    }
    let clip = p.with_clip_rect(r);
    let inner = r.shrink2(vec2(16.0, if agent { 12.0 } else { 14.0 }));
    // the icon in its well
    // whole points per cell, so the pixels stay sharp: 2 on a step, 3 on the agent's bar
    let well_side = if agent { 48.0 } else { 40.0 };
    let well = Rect::from_min_size(pos2(inner.min.x, if agent { r.center().y - well_side / 2.0 } else { inner.min.y }), vec2(well_side, well_side));
    clip.rect_filled(well, 0.0, pal.well);
    let icon_side = if agent { 36.0 } else { 24.0 };
    let icon_colour = if ready || agent { pal.accent } else { pal.accent.gamma_multiply(0.7) };
    icon(&clip, t.step, well.center() - vec2(icon_side, icon_side) / 2.0, icon_side, icon_colour);

    // the footer: the action and its key on the right, the state on the left
    let foot_y = if agent { r.center().y } else { inner.max.y - 9.0 };
    let action_font = Tokens::semibold(13.0);
    let aw = ctx.fonts_mut(|f| f.layout_no_wrap(t.action.to_string(), action_font.clone(), pal.text).size().x);
    let ax = inner.max.x - aw;
    clip.text(pos2(ax, foot_y), Align2::LEFT_CENTER, t.action, action_font, if t.hot { pal.accent } else { pal.text });
    let kr = Rect::from_center_size(pos2(ax - 17.0, foot_y), vec2(20.0, 20.0));
    clip.rect_filled(kr, 0.0, if t.hot { pal.accent } else { pal.desk });
    clip.rect_stroke(kr, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
    clip.text(kr.center(), Align2::CENTER_CENTER, t.key, Tokens::ui(11.5), if t.hot { pal.desk } else { pal.accent });
    let (colour, filled) = state_look(t.state);
    let sw = ctx.fonts_mut(|f| f.layout_no_wrap(t.state_word.to_string(), Tokens::ui(12.0), colour).size().x);
    let sx = if agent { kr.min.x - 28.0 - sw } else { inner.min.x + 14.0 };
    let dot = pos2(sx - 10.0, foot_y);
    if filled {
        clip.circle_filled(dot, 4.0, colour);
    } else {
        clip.circle_stroke(dot, 3.5, Stroke::new(1.4, colour));
    }
    clip.text(pos2(sx, foot_y), Align2::LEFT_CENTER, t.state_word, Tokens::ui(12.0), colour);

    // the name, the promise and learn more
    let link_at = if agent {
        let x = well.max.x + 16.0;
        let name_r = clip.text(pos2(x, r.center().y - 10.0), Align2::LEFT_CENTER, t.name, Tokens::semibold(16.0), pal.text);
        let room = (sx - 34.0) - x;
        let g = ctx.fonts_mut(|f| f.layout_no_wrap(t.line.to_string(), promise_font(), pal.soft));
        let line_y = r.center().y + 11.0;
        clip.with_clip_rect(Rect::from_min_max(pos2(x, r.min.y), pos2(x + room.max(0.0), r.max.y))).galley(pos2(x, line_y - g.size().y / 2.0), g, pal.soft);
        pos2(name_r.max.x + 14.0, name_r.center().y - 9.0)
    } else {
        let x = well.max.x + 14.0;
        clip.text(pos2(x, well.min.y + 1.0), Align2::LEFT_TOP, format!("0{}", t.key), Tokens::mono(10.5), pal.dim);
        // a long name ("edit · color · export") on a narrow card gets smaller, not cut at the edge
        let wide = ctx.fonts_mut(|f| f.layout_no_wrap(t.name.to_string(), Tokens::semibold(17.0), pal.text).size().x);
        let size = name_size(wide, inner.max.x - x);
        clip.text(pos2(x, well.max.y + 1.0), Align2::LEFT_BOTTOM, t.name, Tokens::semibold(size), pal.text);
        let g = ctx.fonts_mut(|f| f.layout(t.line.to_string(), promise_font(), pal.soft, inner.width()));
        let text_top = well.max.y + 10.0;
        clip.with_clip_rect(Rect::from_min_max(pos2(inner.min.x, text_top), pos2(inner.max.x, foot_y - 14.0))).galley(pos2(inner.min.x, text_top), g, pal.soft);
        // learn more in the header's top right, where the site's "?" was
        let lw = ctx.fonts_mut(|f| f.layout_no_wrap(format!("{} ↗", tl!("learn more")), Tokens::ui(12.0), pal.soft).size().x);
        pos2(inner.max.x - lw, well.min.y)
    };
    crate::hyprcut_site::tile_link(app, ui, p, t.step.key(), link_at);
}

/// The step name's size on a card: 17 points, smaller where a name `wide` points wide at 17 does
/// not fit `room`, down to 12. Pure.
fn name_size(wide: f32, room: f32) -> f32 {
    if wide <= room || wide <= 0.0 { 17.0 } else { (17.0 * room / wide).floor().max(12.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_name_too_wide_for_its_card_gets_smaller() {
        assert_eq!(name_size(120.0, 200.0), 17.0, "a name that fits keeps its size");
        let size = name_size(230.0, 190.0);
        assert!(size < 17.0 && 230.0 * size / 17.0 <= 190.0, "{size}");
        assert!(name_size(900.0, 100.0) >= 12.0, "never smaller than 12");
    }

    #[test]
    fn every_icon_is_a_full_square_of_cells() {
        for step in Step::ALL {
            let rows = cells(step);
            assert!(rows.iter().all(|r| r.len() == CELLS), "{step:?}: every row {CELLS} cells");
            assert!(rows.iter().any(|r| r.contains('#')), "{step:?}: something lit");
        }
    }
}
