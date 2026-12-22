//! The timeline as our overlays see it (Jesper Makes fork, 16 Dec 2026).
//!
//! Since upstream moved the timeline into craft-libs (`craft::timeline::ui::Timeline`), the app no
//! longer lays out the rows itself: the panel reports them after each pass (`TimelineOutput::rows`
//! and `axis`, kept in `app.tl`). Our drawings on top of the timeline (the fit lane, the in and out
//! range, chapter names, the time flag) were written against the old app layout; [`Layout`] is
//! that layout again, rebuilt from what the panel reported, so they keep their maths.
//!
//! Read-only: nothing here changes the timeline. Built after the panel's `show_at`, from the rows
//! of the same pass.

use egui::{Pos2, Rect, pos2};
use filmcraft_project::{ClipId, Sequence, TrackId, TrackKind};
use filmcraft_time::Tick;

use crate::FilmcraftApp;

/// One shown track row.
#[derive(Clone, Debug)]
pub struct Row {
    pub track: TrackId,
    pub kind: TrackKind,
    /// The track's index within its kind (V1 is 0).
    pub index: usize,
    /// The row as laid out; a row scrolled partly out of its pane reaches past it.
    pub rect: Rect,
    /// The part of `rect` its own pane shows; zero high when it is scrolled out.
    pub visible: Rect,
}

/// The time area and its rows, in screen points.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The time area: the lanes' left edge to their right edge, over every shown row.
    pub content: Rect,
    /// The ruler band above the rows: the widget egui drew there ([`ruler_band`]), else a band of
    /// [`RULER_H`] above the first row.
    pub ruler: Rect,
    pub rows: Vec<Row>,
    /// Points a second, as shown this pass (eased while a zoom runs).
    pub pps: f64,
    /// The time at the left edge, in seconds.
    pub scroll: f64,
    /// The y between the video rows (above) and the audio rows (below).
    pub split_y: f32,
    axis: craft::timeline::ui::TimeAxis,
}

/// How tall the ruler band is taken to be when the rows give no better answer.
const RULER_H: f32 = 28.0;

/// The ruler among this pass's widgets: the band that starts at the lanes' left edge, spans most
/// of the time area and ends above the first row's top, the lowest such. Above the rows the panel
/// draws only the marker strip and the ruler there, as one band.
fn ruler_band(panel: Rect, left: f32, right: f32, top: f32) -> Option<Rect> {
    pick_ruler(crate::hyprcut_access::widget_rects(|r| is_ruler(r, panel, left, right, top)))
}

/// Whether `r` can be the ruler: at the lanes' left edge, over most of the time area, above the
/// rows, a band's height, inside the panel.
fn is_ruler(r: Rect, panel: Rect, left: f32, right: f32, top: f32) -> bool {
    (r.min.x - left).abs() < 2.0
        && r.width() >= 0.5 * (right - left)
        && r.max.y <= top + 1.0
        && (8.0..=160.0).contains(&r.height())
        && panel.expand(2.0).contains_rect(r)
}

/// The lowest of the candidates, the tallest of equals: the band right above the rows.
fn pick_ruler(bands: Vec<Rect>) -> Option<Rect> {
    bands.into_iter().max_by(|a, b| a.max.y.total_cmp(&b.max.y).then(a.height().total_cmp(&b.height())))
}

impl Layout {
    /// The layout the timeline panel reported for the active sequence in its last pass inside
    /// `panel`, or `None` before it was shown.
    pub fn of(app: &FilmcraftApp, panel: Rect) -> Option<Layout> {
        let seq_id = app.session.state.active_sequence;
        if !app.tl.lays_out(seq_id) {
            return None;
        }
        let axis = app.tl.axis?;
        let seq = app.session.active_sequence()?;
        let mut rows = Vec::new();
        for r in &app.tl.rows {
            let track = TrackId(r.track.0);
            let kind = match r.kind {
                craft::timeline::TrackKind::Video => TrackKind::Video,
                craft::timeline::TrackKind::Audio => TrackKind::Audio,
                _ => continue,
            };
            let list = if kind == TrackKind::Video { &seq.video_tracks } else { &seq.audio_tracks };
            let index = list.iter().position(|t| t.id == track).unwrap_or(0);
            rows.push(Row { track, kind, index, rect: r.rect, visible: r.visible });
        }
        let left = app.tl.rows.iter().map(|r| r.lane_left).fold(f32::INFINITY, f32::min);
        let left = if left.is_finite() { left } else { panel.min.x };
        let shown: Vec<Rect> = app.tl.rows.iter().map(|r| r.visible).filter(|v| v.height() > 0.0).collect();
        let top = shown.iter().map(|v| v.min.y).fold(f32::INFINITY, f32::min);
        let bottom = shown.iter().map(|v| v.max.y).fold(f32::NEG_INFINITY, f32::max);
        let (top, bottom) = if top.is_finite() && bottom > top { (top, bottom) } else { (panel.min.y + RULER_H, panel.max.y) };
        // the lanes end where the panel laid its rows out (before the scroll bar's gutter), and the
        // ruler is the band egui drew at the lanes' left edge right above them. Both come from the
        // panel's own output and egui's widget record, never the access tree, which a user's
        // window builds only for a screen reader or an agent (our design notes on dialog keys, 19 Dec 2026)
        let rows_right = app.tl.rows.iter().map(|r| r.rect.max.x).fold(f32::NEG_INFINITY, f32::max);
        let right = if rows_right > left { rows_right.min(panel.max.x) } else { panel.max.x };
        let content = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
        let guess = Rect::from_min_max(pos2(left, (top - RULER_H).max(panel.min.y)), pos2(panel.max.x, top));
        let ruler = ruler_band(panel, left, right, top).unwrap_or(guess);
        let video_bottom = rows.iter().filter(|r| r.kind == TrackKind::Video).map(|r| r.visible.max.y).fold(f32::NEG_INFINITY, f32::max);
        let audio_top = rows.iter().filter(|r| r.kind == TrackKind::Audio && r.visible.height() > 0.0).map(|r| r.visible.min.y).fold(f32::INFINITY, f32::min);
        let split_y = if video_bottom.is_finite() {
            video_bottom
        } else if audio_top.is_finite() {
            audio_top
        } else {
            content.center().y
        };
        Some(Layout { content, ruler, rows, pps: axis.view.points_per_second, scroll: axis.view.start.seconds(), split_y, axis })
    }

    pub fn x_of(&self, t: Tick) -> f32 {
        self.axis.x_of(t, self.content.min.x)
    }

    pub fn tick_at(&self, x: f32) -> Tick {
        self.axis.tick_at(x, self.content.min.x)
    }

    /// The row whose shown part holds `y`.
    pub fn row_at(&self, y: f32) -> Option<&Row> {
        self.rows.iter().find(|r| r.visible.min.y <= y && y < r.visible.max.y)
    }

    /// The part of `row` its own pane shows.
    pub fn shown(&self, row: &Row) -> Rect {
        row.visible
    }

    /// The clip body under `pos`: its id, and whether `pos` is within `edge` points of one of its ends.
    pub fn clip_at(&self, seq: &Sequence, pos: Pos2, edge: f32) -> Option<(ClipId, bool)> {
        let row = self.row_at(pos.y)?;
        let tr = seq.track(row.track)?;
        let t = self.tick_at(pos.x);
        let it = tr.items.iter().find(|it| it.start <= t && t < it.end())?;
        let near = (self.x_of(it.start) - pos.x).abs() <= edge || (self.x_of(it.end()) - pos.x).abs() <= edge;
        Some((it.id, near))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    /// The widgets the lab's door film drew (19 Dec, measured with the access tree on, whose ruler
    /// node was the first one): the ruler is found among them without the tree.
    #[test]
    fn the_ruler_is_the_band_above_the_rows_at_the_lanes_left_edge() {
        let (panel, left, right, top) = (rect(510.8, 567.7, 1479.7, 956.3), 754.75, 1479.69, 722.03);
        let ruler = rect(754.8, 567.7, 1479.7, 623.7);
        let widgets = [
            ruler,
            rect(754.8, 627.7, 1479.7, 940.3),  // the track panes, below the first row's top
            rect(510.8, 567.7, 754.0, 623.7),   // the timecode and toolbar over the headers
            rect(754.8, 722.0, 900.0, 782.0),   // a clip on V1
            rect(754.8, 567.7, 1479.7, 580.0),  // a strip inside the ruler band, higher up
            rect(1300.0, 600.0, 1479.7, 620.0), // a control at the ruler's right end
        ];
        let found = pick_ruler(widgets.into_iter().filter(|r| is_ruler(*r, panel, left, right, top)).collect());
        assert_eq!(found, Some(ruler));
    }
}
