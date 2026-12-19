//! The look of a caption track in Properties (Jesper Makes fork, 15 Dec 2026).
//!
//! A caption's look (font, size, colour, box, outline, where it sits) belongs to its caption track:
//! one change restyles every caption on it. Stock shows those controls only in the Text panel's
//! Captions tab, which his layout does not have, so a click on a caption gave him its words and
//! nothing to change how they look. Here, under the caption's text in Properties: stock's own
//! style strip (font, style, size, colour, box, align, top/middle/bottom) and the settings it
//! leaves out (box colour, outline, distance from the edge, line spacing), every change one
//! `captions.setStyle`. Stock with the skin off. One hook, in `panels/text.rs`.

use egui::{Color32, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// Draw the look of caption track `track_idx` from the cursor of `ui` down.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, track_idx: usize, actions: &mut Vec<(String, Value)>) {
    if !crate::hyprcut::enabled() {
        return;
    }
    // the panel is shorter than the look: it scrolls, the caption's text above it stays put
    egui::ScrollArea::vertical()
        .id_salt("hyprcut-caption-look")
        .max_height(ui.available_height())
        .auto_shrink([false, true])
        .show(ui, |ui| look(app, ui, track_idx, actions));
}

fn look(app: &mut FilmcraftApp, ui: &mut egui::Ui, track_idx: usize, actions: &mut Vec<(String, Value)>) {
    let Some(tr) = app.session.active_sequence().and_then(|q| q.caption_tracks.get(track_idx)).cloned() else { return };
    let t = crate::hyprcut::tokens();
    ui.add_space(14.0);
    ui.label(egui::RichText::new(tl!("Look")).font(Tokens::semibold(12.5)).color(t.text));
    ui.label(egui::RichText::new(tlf!("Every caption on C{n} changes with it.", n = track_idx + 1)).size(11.0).color(t.text_dim));
    ui.add_space(4.0);
    crate::panels::text::captions::hyprcut_style_strip(ui, &tr, actions);
    ui.add_space(8.0);
    let st = tr.style;
    let id = tr.id.0;
    let row = |ui: &mut egui::Ui, label: &str| {
        ui.add_sized(vec2(90.0, 22.0), egui::Label::new(egui::RichText::new(label).size(12.0).color(t.text_dim)));
    };
    ui.horizontal(|ui| {
        row(ui, tl!("Box colour"));
        let mut c = Color32::from_rgba_unmultiplied(st.background_color[0], st.background_color[1], st.background_color[2], st.background_color[3]);
        let r = egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend);
        app.auto.add("properties.caption.look.boxColour", r.rect, "Box colour");
        if r.changed() {
            actions.push(("captions.setStyle".into(), json!({"track": id, "backgroundColor": c.to_srgba_unmultiplied(), "background": true})));
        }
    });
    ui.horizontal(|ui| {
        row(ui, tl!("Outline"));
        let mut w = st.outline;
        let r = ui.add(crate::hyprcut_widgets::number_drag(&mut w).range(0.0..=40.0).speed(0.2).suffix(" px"));
        app.auto.add("properties.caption.look.outline", r.rect, "Outline width");
        if done(ui, &r) {
            actions.push(("captions.setStyle".into(), json!({"track": id, "outline": w})));
        }
        let mut c = Color32::from_rgba_unmultiplied(st.outline_color[0], st.outline_color[1], st.outline_color[2], st.outline_color[3]);
        let r = egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque);
        app.auto.add("properties.caption.look.outlineColour", r.rect, "Outline colour");
        if r.changed() {
            actions.push(("captions.setStyle".into(), json!({"track": id, "outlineColor": c.to_srgba_unmultiplied()})));
        }
    });
    ui.horizontal(|ui| {
        row(ui, tl!("From the edge"));
        let mut m = st.margin * 100.0;
        let r = ui.add(crate::hyprcut_widgets::number_drag(&mut m).range(0.0..=45.0).speed(0.2).suffix(" %"));
        app.auto.add("properties.caption.look.margin", r.rect, "Distance from the edge");
        if done(ui, &r) {
            actions.push(("captions.setStyle".into(), json!({"track": id, "margin": m / 100.0})));
        }
    });
    ui.horizontal(|ui| {
        row(ui, tl!("Line spacing"));
        let mut s = st.line_spacing;
        let r = ui.add(crate::hyprcut_widgets::number_drag(&mut s).range(0.8..=4.0).speed(0.01));
        app.auto.add("properties.caption.look.lineSpacing", r.rect, "Line spacing");
        if done(ui, &r) {
            actions.push(("captions.setStyle".into(), json!({"track": id, "lineSpacing": s})));
        }
    });
}

/// A drag that ended (not by Escape), or a typed value: one undo step per change.
fn done(ui: &egui::Ui, r: &egui::Response) -> bool {
    let escaped = r.drag_stopped() && crate::framework::escape_pressed(ui.ctx());
    !escaped && (r.drag_stopped() || (r.changed() && !r.dragged()))
}
