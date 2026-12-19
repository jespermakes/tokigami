// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the mark on clips that carry alternative takes (Jesper Makes fork, 19 Dec 2026, AG-13).
//!
//! A clip with takes (`filmcraft_engine::hyprcut_alt_takes`) gets a small pill in its top right
//! corner: `+2` for two alternatives, in the theme's accent. The hover says why the clip holds what
//! it holds and lists the takes; a click swaps (the same `hyprcut.alt.swap` the key Alt+T runs, one
//! undo step). Each pill is in the access tree as a button named "Alternative takes: 2 …" and
//! registered for automation as `timeline.alt.<clip id>`.
//!
//! A swap, from the key, a click or the agent, is said once through a polite live region ("Take
//! swapped on c12: the steadier one"), so a change away from the keyboard's focus is announced.
//!
//! Hook: `hyprcut_timeline::over` ([`over`]).

use std::collections::BTreeMap;
use std::sync::Mutex;

use egui::{Rect, Sense, pos2, vec2};
use filmcraft_engine::hyprcut_alt_takes::{self as alt, Alts};
use filmcraft_project::{ItemId, Sequence, TrackItem};
use serde_json::json;

use crate::FilmcraftApp;
use crate::hyprcut::{Tokens, enabled, tokens};
use crate::hyprcut_tl_layout::Layout;

/// What each clip with takes showed at the last pass: (sequence, clip) to (file, source in).
type Seen = BTreeMap<(u64, u64), (u64, i64)>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
/// The last thing said to a screen reader, so each is said once.
static SAID: Mutex<String> = Mutex::new(String::new());

/// Narrowest clip that gets a pill, in points.
const MIN_W: f32 = 28.0;

/// The pill's accessible name: what it is, how many, the key, and why the clip holds what it holds.
pub fn name(id: u64, a: &Alts) -> String {
    let mut out = tlf!("Alternative takes on c{clip}: {count}. Alt+T swaps", clip = id, count = a.takes.len());
    if !a.why.is_empty() {
        out.push_str(&format!(". {} {}", tl!("Now:"), a.why));
    }
    out
}

fn hover(app: &FilmcraftApp, it: &TrackItem, a: &Alts) -> String {
    let file = |id: ItemId| app.session.project.item(id).map(|i| i.name.clone()).unwrap_or_default();
    let mut out = format!("{} · {}", tl!("Alternative takes"), alt::KEY);
    out.push_str(&format!("\n{} {}", tl!("Now:"), file(it.item)));
    if !a.why.is_empty() {
        out.push_str(&format!(" · {}", a.why));
    }
    for (i, t) in a.takes.iter().enumerate() {
        out.push_str(&format!("\n{}. {} @ {:.2} s", i + 1, file(t.item), t.source_in.seconds()));
        if !t.why.is_empty() {
            out.push_str(&format!(" · {}", t.why));
        }
    }
    out
}

/// Said once to a screen reader, politely.
fn announce(ctx: &egui::Context, text: &str) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = !text.is_empty() && *said != text;
    if fresh {
        *said = text.to_string();
    }
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-alt-live"), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(said.clone());
    });
}

/// Hook, `hyprcut_timeline::over`: a pill on every shown clip with takes, and the live region.
pub fn over(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, layout: &Layout) {
    if !enabled() {
        return;
    }
    let t = tokens();
    let content = layout.content;
    let painter = ui.painter_at(content);
    let font = Tokens::ui(10.0);
    let seq_id = app.session.state.active_sequence.map_or(0, |i| i.0);
    let mut now: Seen = BTreeMap::new();
    let mut said = String::new();
    let mut swap: Option<u64> = None;
    let previous = SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for row in &layout.rows {
        let Some(tr) = seq.track(row.track) else { continue };
        let shown = row.visible;
        if shown.height() <= 0.0 {
            continue;
        }
        for it in &tr.items {
            let Some(a) = alt::alts_of(it) else { continue };
            let key = (seq_id, it.id.0);
            now.insert(key, (it.item.0, it.source_in.0));
            if let Some(prev) = previous.as_ref().and_then(|p| p.get(&key))
                && *prev != (it.item.0, it.source_in.0)
            {
                said = if a.why.is_empty() {
                    tlf!("Take swapped on c{clip}", clip = it.id.0)
                } else {
                    tlf!("Take swapped on c{clip}: {why}", clip = it.id.0, why = a.why)
                };
            }
            let (x0, x1) = (layout.x_of(it.start), layout.x_of(it.end()));
            if x1 - x0 < MIN_W || x1 < content.min.x || x0 > content.max.x {
                continue;
            }
            let text = format!("+{}", a.takes.len());
            let galley = painter.layout_no_wrap(text, font.clone(), t.panel_bg);
            let size = vec2(galley.size().x + 8.0, galley.size().y + 2.0);
            let right = x1.min(content.max.x) - 3.0;
            let pill = Rect::from_min_size(pos2(right - size.x, shown.min.y + 2.0), size);
            if pill.min.x < x0.max(content.min.x) {
                continue;
            }
            painter.rect_filled(pill, t.radius.min(4.0), t.accent);
            painter.galley(pos2(pill.min.x + 4.0, pill.min.y + 1.0), galley, t.panel_bg);
            let label = name(it.id.0, &a);
            let r = ui.interact(pill.intersect(content), egui::Id::unique(("hyprcut-alt", it.id.0)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            let r = r.on_hover_text(hover(app, it, &a));
            app.auto.add_response(&format!("timeline.alt.{}", it.id.0), &r, &label);
            if r.clicked() {
                swap = Some(it.id.0);
            }
        }
    }
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    let ctx = ui.ctx().clone();
    if let Some(id) = swap {
        if let Err(e) = crate::menus::invoke(app, &ctx, alt::SWAP, json!({"clip": id})) {
            app.status(e);
        }
        ctx.request_repaint();
    }
    if !said.is_empty() {
        app.status(said.clone());
    }
    announce(&ctx, &said);
}
