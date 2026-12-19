// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the Story row in the Project panel (Jesper Makes fork, 18 Dec 2026, AF-5).
//!
//! One line under the kits: a Story button and the first line of the film's story notes (what the
//! film is for, who for, what is open), or the question that asks for them. The button, or a click
//! on the line, opens a few lines of text right there in the panel (edit in place, no window); the
//! caret goes into it at once. Every change runs `hyprcut.notes.set` with a merge key, so a run of
//! typing is one undo step, and the agent and the control door write the same notes through the
//! same command (`filmcraft_engine::hyprcut_notes`). The notes live in the film's stock notes field.
//!
//! Keyboard: Tab reaches the Story button, Enter or Space opens and puts the caret in the text,
//! Escape leaves the text (it keeps what was typed), the button closes it again.
//!
//! One hook: `hyprcut_media::above_bin` calls [`row`] under the kits, in the main Project panel.

use craft::behavior::EditEvent;
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::runtime::focus::{self, FocusTarget};
use craft::ui::text::TextField;
use egui::{Rect, Sense, pos2, vec2};
use serde_json::json;

use crate::FilmcraftApp;

const ROW_H: f32 = 24.0;
/// The open text's height, in lines.
const OPEN_LINES: usize = 5;
const GAP: f32 = 4.0;

/// The question the row asks before anything is written.
fn prompt() -> &'static str {
    tl!("What is this film for, who is it for, and what is still open?")
}

/// The first line of the notes with words in it, or `None` when there are none.
fn headline(notes: &str) -> Option<&str> {
    notes.lines().map(str::trim).find(|l| !l.is_empty())
}

/// Draw the Story row from `y` across `rect`; gives back the y under it.
pub fn row(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, y: f32) -> f32 {
    if !crate::hyprcut::enabled() {
        return y;
    }
    let t = crate::hyprcut::tokens();
    let open_id = egui::Id::unique("hyprcut.story.open");
    let focus_id = egui::Id::unique("hyprcut.story.focus");
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let line = Rect::from_min_size(pos2(rect.min.x + 8.0, y + GAP), vec2((rect.width() - 16.0).max(0.0), ROW_H));

    let word = tl!("Story").to_string();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = ui.painter().layout_no_wrap(word.clone(), font, t.text).size().x + ui.spacing().button_padding.x * 2.0;
    let at = Rect::from_min_size(line.min, vec2(w.min(line.width()), ROW_H));
    let tip =
        if open { tl!("Close the story notes") } else { tl!("What the film is for, who it is for and what is open: saved in the film, read by the agent") };
    let button = ui.put(at, egui::Button::new(word.as_str()).small().selected(open)).on_hover_text(tip);
    // the button shows selected while the text is open
    app.auto.add_response("project.story", &button, &word);

    let notes = app.session.project.notes.clone();
    let rest = Rect::from_min_max(pos2(at.max.x + ui.spacing().item_spacing.x, line.min.y), line.max);
    let (text, color) = match headline(&notes) {
        Some(first) => (first.to_string(), t.text),
        None => (prompt().to_string(), t.text_faint),
    };
    // from the left, next to the button (`put` would centre it in the rest of the row)
    let mut beside = ui.new_child(egui::UiBuilder::new().max_rect(rest).id_salt("hyprcut.story.line").layout(egui::Layout::left_to_right(egui::Align::Center)));
    beside.set_clip_rect(rest.intersect(ui.clip_rect()));
    let label = beside.add(egui::Label::new(egui::RichText::new(text).small().color(color)).truncate().sense(Sense::click()));
    if button.clicked() || label.clicked() {
        open = !open || label.clicked();
        ui.ctx().data_mut(|d| {
            d.insert_temp(open_id, open);
            d.insert_temp(focus_id, open);
        });
    }
    if !open {
        return line.max.y;
    }

    let area = Rect::from_min_size(pos2(line.min.x, line.max.y + GAP), vec2(line.width(), ROW_H * OPEN_LINES as f32));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("hyprcut.story.text"));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    let mut text = notes;
    let output = TextField::new(tl!("Story notes"), Bind::bound(&mut text))
        .placeholder(prompt())
        .lines(OPEN_LINES)
        .max_lines(OPEN_LINES)
        .sizing(Sizing::Fill)
        .escape_keeps()
        .automation_key("project.story.text")
        .show(&mut child);
    if ui.ctx().data_mut(|d| d.remove_temp::<bool>(focus_id)).unwrap_or(false) {
        // craft's one path to programmatic focus: egui's own request_focus leaves the field without its caret
        focus::request(ui.ctx(), FocusTarget::Id(output.response.id));
    }
    for event in &output.events {
        let value = match event {
            EditEvent::Update { value, .. } => value,
            EditEvent::Set { after, .. } | EditEvent::Commit { after, .. } => after,
            _ => &text,
        };
        let key = format!("story:{}", event.id().map_or(0, |id| id.0));
        if let Err(error) = crate::value_edit::run(app, event, "hyprcut.notes.set", json!({"text": value}), &key) {
            app.ui.status = error;
        }
    }
    area.max.y
}
