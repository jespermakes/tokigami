// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: an agent's proposal as ghosts on the timeline (Jesper Makes fork, AG-06, 19 Dec 2026).
//!
//! When the agent panel ends a turn as a proposal (`hyprcut.agent.end {"preview":true}`), the film
//! is back as it was and the turn's result waits beside it (`filmcraft_engine::hyprcut_agent_turn`).
//! This draws that result over the clips, so he sees what the agent wants before it lands:
//!
//! - a clip it adds: a dashed outline with a light fill and a plus;
//! - a clip it removes: hatched across, with a minus;
//! - a clip it moves: a dashed outline where it goes, a dotted one where it is, an arrow between;
//! - a clip it trims: a dashed outline at its new length, with a double arrow;
//! - a clip it changes in place (effects, speed, gain): a dotted outline with a dot;
//! - a cut through a clip: a dashed line through the track at the cut, with a cross at its top;
//! - a transition it adds or removes: a bow tie at the foot of the track, crossed out when removed.
//!
//! Every kind has its own line style and mark, not only its colour (AGENTS.md rule 21). The colours
//! are the theme's accent, danger and dim text. A band at the top of the clips says what the
//! proposal comes to and holds Accept and Reject (`hyprcut.agent.accept`, Alt+A, and
//! `hyprcut.agent.reject`, Alt+R); both are buttons in the access tree and registered for
//! automation as `timeline.ghost.accept` and `timeline.ghost.reject`. Each ghost is a labelled node
//! in the access tree too ("Proposed: trim c12 Interview"). A new proposal is said once through a
//! polite live region.
//!
//! Hook: `hyprcut_timeline::over` ([`over`]).

use std::sync::Mutex;

use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::hyprcut_agent_turn::{self as turn, ACCEPT, REJECT};
use filmcraft_engine::hyprcut_ghost::{self as ghost, Change, Counts, Ghost};
use filmcraft_project::{ItemId, Sequence};
use serde_json::json;

use crate::FilmcraftApp;
use crate::hyprcut::{Tokens, enabled, tokens};
use crate::hyprcut_tl_layout::Layout;

/// The ghosts of the last pass, kept while the proposal, the film and the sequence are the same.
struct Cached {
    key: (usize, usize, Option<ItemId>),
    ghosts: Vec<Ghost>,
    counts: Counts,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
/// The last thing said to a screen reader, so each is said once.
static SAID: Mutex<String> = Mutex::new(String::new());

/// Height of the band with the proposal's summary and its two buttons.
const BAND_H: f32 = 26.0;
/// More ghosts than this get no node of their own in the access tree (the band still counts them).
const MAX_NODES: usize = 300;

/// The ghosts and counts for the waiting proposal on the open sequence; None when none waits.
fn current(app: &FilmcraftApp) -> Option<(Vec<Ghost>, Counts, String, Option<&'static str>)> {
    let p = turn::proposal(&app.session)?;
    let seq = app.session.state.active_sequence;
    let key = (std::sync::Arc::as_ptr(&app.session.project) as usize, std::sync::Arc::as_ptr(p.after) as usize, seq);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.as_ref().is_none_or(|c| c.key != key) {
        let base = &app.session.project;
        let ghosts = match seq.and_then(|id| Some((base.sequence(id)?, p.after.sequence(id)?))) {
            Some((a, b)) => ghost::ghosts(a, b),
            None => Vec::new(),
        };
        let counts = ghost::counts(base, p.after, seq, &ghosts);
        *cache = Some(Cached { key, ghosts, counts });
    }
    let c = cache.as_ref()?;
    Some((c.ghosts.clone(), c.counts.clone(), p.label.to_string(), p.stale))
}

/// What the proposal comes to, in words: "2 added, 1 trimmed, 3 markers added".
pub fn summary(c: &Counts) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut add = |n: usize, text: String| {
        if n > 0 {
            parts.push(text);
        }
    };
    let mut count = |n: usize, one: &str, many: String| add(n, if n == 1 { one.to_string() } else { many });
    count(c.cuts, tl!("1 cut"), tlf!("{n} cuts", n = c.cuts));
    count(c.added, tl!("1 added"), tlf!("{n} added", n = c.added));
    count(c.removed, tl!("1 removed"), tlf!("{n} removed", n = c.removed));
    count(c.moved, tl!("1 moved"), tlf!("{n} moved", n = c.moved));
    count(c.trimmed, tl!("1 trimmed"), tlf!("{n} trimmed", n = c.trimmed));
    count(c.changed, tl!("1 changed"), tlf!("{n} changed", n = c.changed));
    count(c.transitions_added, tl!("1 transition added"), tlf!("{n} transitions added", n = c.transitions_added));
    count(c.transitions_removed, tl!("1 transition removed"), tlf!("{n} transitions removed", n = c.transitions_removed));
    count(c.markers_added, tl!("1 marker added"), tlf!("{n} markers added", n = c.markers_added));
    count(c.markers_removed, tl!("1 marker removed"), tlf!("{n} markers removed", n = c.markers_removed));
    count(c.markers_changed, tl!("1 marker changed"), tlf!("{n} markers changed", n = c.markers_changed));
    count(c.other_sequences, tl!("1 other sequence changed"), tlf!("{n} other sequences changed", n = c.other_sequences));
    count(c.new_sequences, tl!("1 new sequence"), tlf!("{n} new sequences", n = c.new_sequences));
    if c.project_changed {
        parts.push(tl!("project changed").to_string());
    }
    if parts.is_empty() {
        return tl!("no change on this sequence").to_string();
    }
    parts.join(", ")
}

/// One ghost's name in the access tree.
fn node_name(g: &Ghost) -> String {
    let clip = g.clip.map_or_else(String::new, |c| format!("c{}", c.0));
    match g.change {
        Change::Added => tlf!("Proposed: add {clip} {name}", clip = clip, name = g.name),
        Change::Removed => tlf!("Proposed: remove {clip} {name}", clip = clip, name = g.name),
        Change::Moved => tlf!("Proposed: move {clip} {name}", clip = clip, name = g.name),
        Change::Trimmed => tlf!("Proposed: trim {clip} {name}", clip = clip, name = g.name),
        Change::Changed => tlf!("Proposed: change {clip} {name}", clip = clip, name = g.name),
        Change::Cut => tlf!("Proposed: cut {name}", name = g.name),
        Change::TransitionAdded => tlf!("Proposed: add transition {name}", name = g.name),
        Change::TransitionRemoved => tlf!("Proposed: remove transition {name}", name = g.name),
    }
}

fn dashed(painter: &egui::Painter, r: Rect, stroke: Stroke, dash: f32, gap: f32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    painter.extend(Shape::dashed_line(&pts, stroke, dash, gap));
}

fn hatch(painter: &egui::Painter, r: Rect, stroke: Stroke) {
    let p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let step = 7.0;
    let mut x = r.min.x - r.height();
    while x < r.max.x {
        p.line_segment([pos2(x, r.max.y), pos2(x + r.height(), r.min.y)], stroke);
        x += step;
    }
}

/// The mark of a kind, drawn in a square at `c`: plus, minus, arrow, double arrow, dot. Shapes, not
/// glyphs, so every font draws them.
fn mark(painter: &egui::Painter, c: Pos2, change: Change, color: Color32) {
    let s = Stroke::new(1.6, color);
    let h = 4.0;
    match change {
        Change::Added | Change::TransitionAdded => {
            painter.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
            painter.line_segment([c - vec2(0.0, h), c + vec2(0.0, h)], s);
        }
        Change::Removed | Change::TransitionRemoved => {
            painter.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
        }
        Change::Moved => {
            painter.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
            painter.line_segment([c + vec2(h, 0.0), c + vec2(h - 3.0, -3.0)], s);
            painter.line_segment([c + vec2(h, 0.0), c + vec2(h - 3.0, 3.0)], s);
        }
        Change::Trimmed => {
            painter.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
            for d in [-1.0f32, 1.0] {
                painter.line_segment([c + vec2(d * h, 0.0), c + vec2(d * (h - 3.0), -3.0)], s);
                painter.line_segment([c + vec2(d * h, 0.0), c + vec2(d * (h - 3.0), 3.0)], s);
            }
        }
        Change::Changed => {
            painter.circle_filled(c, 2.5, color);
        }
        Change::Cut => {
            painter.line_segment([c - vec2(3.0, 3.0), c + vec2(3.0, 3.0)], s);
            painter.line_segment([c - vec2(3.0, -3.0), c + vec2(3.0, -3.0)], s);
        }
    }
}

/// Hook, `hyprcut_timeline::over`: the waiting proposal's ghosts and its band, over the clips.
pub fn over(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, layout: &Layout) {
    let _ = seq;
    if !enabled() {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some((ghosts, counts, label, stale)) = current(app) else {
        announce(&ctx, "");
        return;
    };
    let t = tokens();
    let content = layout.content;
    let painter = ui.painter_at(content);
    let accent = t.accent;
    let danger = t.danger;
    let dim = t.text_dim;
    let mut nodes = 0;
    for g in &ghosts {
        let Some(row) = layout.rows.iter().find(|r| r.track == g.track) else { continue };
        let shown = row.visible;
        if shown.height() <= 0.0 {
            continue;
        }
        let (x0, x1) = (layout.x_of(g.start), layout.x_of(g.end).max(layout.x_of(g.start) + 2.0));
        if x1 < content.min.x || x0 > content.max.x {
            continue;
        }
        let r = Rect::from_min_max(pos2(x0, shown.min.y + 1.0), pos2(x1, shown.max.y - 1.0));
        let corner = pos2(r.min.x.max(content.min.x) + 8.0, r.min.y + 8.0);
        match g.change {
            Change::Added => {
                painter.rect_filled(r, 0.0, accent.gamma_multiply(0.22));
                dashed(&painter, r, Stroke::new(1.5, accent), 6.0, 3.0);
                mark(&painter, corner, g.change, accent);
            }
            Change::Removed => {
                hatch(&painter, r, Stroke::new(1.2, danger.gamma_multiply(0.8)));
                painter.rect_stroke(r, 0.0, Stroke::new(1.5, danger), StrokeKind::Inside);
                mark(&painter, corner, g.change, danger);
            }
            Change::Moved | Change::Trimmed => {
                if let Some((track, a, b)) = g.was
                    && let Some(old_row) = layout.rows.iter().find(|r| r.track == track)
                {
                    let old = Rect::from_min_max(pos2(layout.x_of(a), old_row.visible.min.y + 1.0), pos2(layout.x_of(b), old_row.visible.max.y - 1.0));
                    dashed(&painter, old, Stroke::new(1.0, dim), 1.5, 2.5);
                    if g.change == Change::Moved {
                        let (from, to) = (old.center(), r.center());
                        painter.line_segment([from, to], Stroke::new(1.2, accent));
                        painter.circle_filled(to, 2.5, accent);
                    }
                }
                painter.rect_filled(r, 0.0, accent.gamma_multiply(0.12));
                dashed(&painter, r, Stroke::new(1.5, accent), 6.0, 3.0);
                mark(&painter, corner, g.change, accent);
            }
            Change::Changed => {
                dashed(&painter, r, Stroke::new(1.5, accent), 1.5, 2.5);
                mark(&painter, corner, g.change, accent);
            }
            Change::Cut => {
                painter.extend(Shape::dashed_line(&[pos2(x0, r.min.y + 12.0), pos2(x0, r.max.y)], Stroke::new(2.0, accent), 4.0, 3.0));
                mark(&painter, pos2(x0, r.min.y + 6.0), g.change, accent);
            }
            Change::TransitionAdded | Change::TransitionRemoved => {
                let color = if g.change == Change::TransitionAdded { accent } else { danger };
                let foot = Rect::from_min_max(pos2(x0, r.max.y - 10.0), pos2(x1, r.max.y));
                painter.add(Shape::convex_polygon(
                    vec![foot.left_top(), foot.center(), foot.left_bottom()],
                    color.gamma_multiply(0.5),
                    Stroke::new(1.0, color),
                ));
                painter.add(Shape::convex_polygon(
                    vec![foot.right_top(), foot.right_bottom(), foot.center()],
                    color.gamma_multiply(0.5),
                    Stroke::new(1.0, color),
                ));
                if g.change == Change::TransitionRemoved {
                    painter.line_segment([foot.left_top(), foot.right_bottom()], Stroke::new(1.5, color));
                }
            }
        }
        let r = if g.change == Change::Cut { Rect::from_min_max(pos2(x0 - 4.0, r.min.y), pos2(x0 + 4.0, r.max.y)) } else { r };
        if nodes < MAX_NODES {
            nodes += 1;
            let name = node_name(g);
            label_node(&ctx, egui::Id::unique(("hyprcut-ghost", g.clip.map(|c| c.0), g.start.0, g.track.0)), r.intersect(content), &name);
        }
    }
    band(app, ui, &ctx, layout, &counts, &label, stale);
}

/// The band at the top of the clips: what the proposal comes to, Accept and Reject.
fn band(app: &mut FilmcraftApp, ui: &mut egui::Ui, ctx: &egui::Context, layout: &Layout, counts: &Counts, label: &str, stale: Option<&str>) {
    let t = tokens();
    let content = layout.content;
    let r = Rect::from_min_size(content.min, vec2(content.width(), BAND_H));
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 0.0, t.panel_bg);
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, if stale.is_some() { t.danger } else { t.accent }), StrokeKind::Inside);
    let keys = |id: &str| app.session.shortcuts.display(id).unwrap_or_default();
    let (accept_keys, reject_keys) = (keys(ACCEPT), keys(REJECT));
    let label: String = if label.chars().count() > 40 { format!("{}…", label.chars().take(39).collect::<String>().trim_end()) } else { label.to_string() };
    let text = match stale {
        None => tlf!("{label}: {summary}", label = label, summary = summary(counts)),
        Some(why) => tlf!("{label} can no longer land: {why}", label = label, why = why),
    };
    let font = Tokens::ui(12.0);
    // the buttons, right to left
    let mut right = r.max.x - 6.0;
    let mut clicked = None;
    let mut buttons: Vec<(&str, String, String, &'static str)> = Vec::new();
    buttons.push((REJECT, tl!("Reject").to_string(), reject_keys, "timeline.ghost.reject"));
    if stale.is_none() {
        buttons.push((ACCEPT, tl!("Accept").to_string(), accept_keys, "timeline.ghost.accept"));
    }
    for (id, word, keys, auto_id) in &buttons {
        let shown = if keys.is_empty() { word.clone() } else { format!("{word}  {keys}") };
        let galley = painter.layout_no_wrap(shown, font.clone(), t.text);
        let size = vec2(galley.size().x + 14.0, BAND_H - 6.0);
        let b = Rect::from_min_size(pos2(right - size.x, r.min.y + 3.0), size);
        right = b.min.x - 6.0;
        let resp = ui.interact(b, egui::Id::unique(("hyprcut-ghost-button", *id)), Sense::click());
        let name = if keys.is_empty() { word.clone() } else { tlf!("{word} agent proposal, {keys}", word = word, keys = keys) };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        app.auto.add_response(auto_id, &resp, &name);
        let primary = *id == ACCEPT;
        let lit = resp.hovered() || resp.has_focus();
        painter.rect_filled(
            b,
            t.radius.min(4.0),
            if primary {
                t.accent
            } else if lit {
                t.hover
            } else {
                t.control_surface
            },
        );
        if resp.has_focus() {
            painter.rect_stroke(b.expand(1.5), t.radius.min(4.0), Stroke::new(1.5, t.focus), StrokeKind::Outside);
        }
        painter.galley(pos2(b.min.x + 7.0, b.center().y - galley.size().y / 2.0), galley, if primary { t.panel_bg } else { t.text });
        if resp.clicked() {
            clicked = Some(*id);
        }
    }
    let text_rect = Rect::from_min_max(pos2(r.min.x + 8.0, r.min.y), pos2(right, r.max.y));
    painter.with_clip_rect(text_rect).text(pos2(text_rect.min.x, r.center().y), egui::Align2::LEFT_CENTER, &text, font, t.text);
    // the whole summary on hover and in the access tree, when the band is too short for it
    label_node(ctx, egui::Id::unique("hyprcut-ghost-summary"), text_rect, &text);
    ui.interact(text_rect, egui::Id::unique("hyprcut-ghost-summary-hover"), Sense::hover()).on_hover_text(&text);
    let said = match stale {
        None => tlf!("Agent proposal waiting: {summary}. {keys} accepts.", summary = summary(counts), keys = keys(ACCEPT)),
        Some(_) => text.clone(),
    };
    announce(ctx, &said);
    if let Some(id) = clicked {
        if let Err(e) = crate::menus::invoke(app, ctx, id, json!({})) {
            app.status(e);
        }
        ctx.request_repaint();
    }
}

/// A read-only label in the access tree at `rect` (a hover-only response gets no node of its own).
fn label_node(ctx: &egui::Context, id: egui::Id, rect: Rect, name: &str) {
    let ppp = ctx.pixels_per_point() as f64;
    ctx.accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_label(name.to_string());
        node.set_bounds(egui::accesskit::Rect {
            x0: rect.min.x as f64 * ppp,
            y0: rect.min.y as f64 * ppp,
            x1: rect.max.x as f64 * ppp,
            y1: rect.max.y as f64 * ppp,
        });
    });
}

fn announce(ctx: &egui::Context, text: &str) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = !text.is_empty() && *said != text;
    if fresh || text.is_empty() {
        *said = text.to_string();
    }
    if said.is_empty() {
        return;
    }
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-ghost-live"), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(said.clone());
    });
}
