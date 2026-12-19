// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: the export page says so when privacy blurs are missing.
//!
//! The rule and the count are in `hyprcut_export_guard.rs` (shared with `filmcraft-cli`); here is
//! the banner on the export page and the hook for command results on the control port.

#[path = "hyprcut_export_guard.rs"]
pub mod guard;

use egui::{Rect, vec2};
use serde_json::Value;

use crate::FilmcraftApp;

/// A command result on its way out of the control port: an export of a film with missing blurs
/// carries the warning (`guard::annotate`). With the skin off, nothing changes.
pub fn annotate(app: &FilmcraftApp, id: &str, params: &Value, out: Value) -> Value {
    guard::annotate(crate::hyprcut::enabled(), &app.session, id, params, out)
}

/// The banner over the export page when the active sequence has missing blurs: it takes its
/// height at the top of the page, and the page's panes stand under it.
pub fn page_warning(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let n = if crate::hyprcut::enabled() { app.session.active_sequence().map_or(0, guard::missing_blurs) } else { 0 };
    if n == 0 {
        return;
    }
    let column = ui.available_rect_before_wrap();
    let t = crate::hyprcut::tokens();
    // the word "Warning" and the sign carry it, not the colour alone
    let text = if n == 1 {
        tlf!("Warning: 1 privacy blur is missing in this film (marker \"{marker}\"). This export must not leave the house.", marker = guard::MARKER)
    } else {
        tlf!("Warning: {n} privacy blurs are missing in this film (markers \"{marker}\"). This export must not leave the house.", n = n, marker = guard::MARKER)
    };
    let pad = vec2(14.0, 10.0);
    let galley = ui.painter().layout(format!("\u{26A0}  {text}"), egui::FontId::proportional(13.0), t.text, column.width() - 2.0 * pad.x);
    let banner = Rect::from_min_size(column.min, vec2(column.width(), galley.size().y + 2.0 * pad.y));
    ui.painter().rect_filled(banner, t.radius, t.panel_bg);
    ui.painter().rect_stroke(banner.shrink(1.0), t.radius, egui::Stroke::new(2.0, t.danger), egui::StrokeKind::Inside);
    let resp = ui.put(banner.shrink2(pad), egui::Label::new(egui::RichText::new(format!("\u{26A0}  {text}")).size(13.0).color(t.text).strong()).wrap());
    app.auto.add_response("export.hyprcut.blurWarning", &resp, &text);
    ui.allocate_rect(Rect::from_min_max(column.min, egui::pos2(column.max.x, banner.max.y + 4.0)), egui::Sense::hover());
}

/// Export ▸ Captions on Hyprcut: captions go in as the Preview shows them, or to a sidecar file.
/// There is no "None": a caption track hidden in the timeline stays out of the film
/// (`filmcraft_engine::hyprcut_export`). `pick` draws the menu (the page's own combo) and returns
/// the chosen row. Returns false with the skin off, and the page draws stock's menu.
pub fn caption_options(ui: &mut egui::Ui, s: &mut filmcraft_export::ExportSettings, pick: impl FnOnce(&mut egui::Ui, &str, &[&str]) -> Option<usize>) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    let modes = [tl!("Burned In, as in the Preview"), tl!("Create Sidecar File")];
    let cur = if s.caption_sidecar.is_some() { modes[1] } else { modes[0] };
    let picked = ui
        .vertical(|ui| {
            let i = pick(ui, cur, &modes);
            ui.label(egui::RichText::new(tl!("To leave captions out, hide the caption track in the timeline.")).size(11.5).weak());
            i
        })
        .inner;
    if let Some(i) = picked {
        s.caption_sidecar = (i == 1).then(|| s.caption_sidecar.clone().unwrap_or_else(|| "srt".into()));
        s.burn_captions = i == 0;
    }
    true
}
