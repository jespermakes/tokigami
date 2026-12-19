// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the comment box at the playhead and the notes on the timeline (Jesper Makes fork,
//! 18 Dec 2026).
//!
//! Shift+N (`hyprcut.note.open`) opens a small box on the timeline at the playhead, with the caret
//! in it. Enter saves a note there (`hyprcut.note.add`, one undo step), Escape closes the box and
//! adds nothing; either way the keyboard goes back where it was. On a frame that already holds a
//! note the key opens that note instead: Enter saves the change, an emptied box or the Delete
//! button deletes it. Each note shows on the timeline as a line through the tracks and a short
//! label at the top, the whole note and the agent's answers on hover; a click opens it. The label
//! counts the agent's replies, and the box shows them under his words, with a button that marks
//! the note done or opens it again (AG-07 leftovers, 19 Dec 2026).
//!
//! The notes themselves are markers (`filmcraft_engine::hyprcut_note`), so the agent reads them in
//! the cut sheet and the control door writes them through the same commands.
//!
//! Hooks: `menus::invoke_command` ([`command`]) and `hyprcut_timeline::over` ([`over`]).

use std::sync::Mutex;

use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::runtime::focus::{self, FocusRequest, FocusTarget};
use craft::ui::text::TextField;
use egui::{Color32, Rect, Sense, pos2, vec2};
use filmcraft_engine::hyprcut_note::{self as note, Note};
use filmcraft_project::{ItemId, Sequence};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::{Tokens, enabled, tokens};
use crate::hyprcut_tl_layout::Layout;

/// The open comment box.
#[derive(Clone, Debug, Default)]
struct BoxState {
    seq: Option<ItemId>,
    at: Tick,
    draft: String,
    /// The note being changed; `None` for a new one.
    editing: Option<u64>,
    /// Put the caret in the box on the next pass.
    focus: bool,
    /// What had the keyboard before the box opened, to give it back.
    before: Option<egui::Id>,
}

static OPEN: Mutex<Option<BoxState>> = Mutex::new(None);
/// The last thing said to a screen reader, so each is said once.
static SAID: Mutex<String> = Mutex::new(String::new());

const BOX_W: f32 = 320.0;
const LABEL_CHARS: usize = 28;

fn open_box() -> Option<BoxState> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_box(b: Option<BoxState>) {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = b;
}

/// True while the comment box is open (tests, the access tree).
pub fn is_open() -> bool {
    open_box().is_some()
}

/// The colour notes have on the timeline: the theme's own colour for their marker label.
fn note_color(app: &FilmcraftApp) -> Color32 {
    let c = crate::panels::labels::rgba(&app.session.prefs.labels, note::COLOR, None);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(c.r), byte(c.g), byte(c.b))
}

fn timecode(seq: &Sequence, t: Tick) -> String {
    let s = &seq.settings;
    filmcraft_time::format_time(t, s.frame_rate, s.drop_frame, s.display, 48000)
}

/// Hook, `menus::invoke_command`: `hyprcut.note.open` opens the box at the playhead.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, _params: &Value) -> Option<Result<Value, String>> {
    if id != note::OPEN || !enabled() {
        return None;
    }
    let Some(seq_id) = app.session.state.active_sequence else {
        return Some(Err(tl!("Open a sequence first: a note stands on its timeline.").to_string()));
    };
    let Some(seq) = app.session.active_sequence() else { return Some(Err(tl!("Open a sequence first: a note stands on its timeline.").to_string())) };
    let at = app.session.playhead();
    let rate = seq.settings.frame_rate;
    let here = note::notes(seq).into_iter().find(|n| rate.frame_at(n.at) == rate.frame_at(at));
    let when = timecode(seq, at);
    let (draft, editing, at) = match &here {
        Some(n) => (n.text.clone(), Some(n.id.0), n.at),
        None => (String::new(), None, at),
    };
    set_box(Some(BoxState { seq: Some(seq_id), at, draft, editing, focus: true, before: ctx.memory(|m| m.focused()) }));
    app.status(if editing.is_some() {
        tlf!("The note at {time}: Enter saves, Escape leaves it", time = when)
    } else {
        tlf!("A note at {time}: Enter saves, Escape cancels", time = when)
    });
    ctx.request_repaint();
    Some(Ok(json!({"open": true, "at": at.seconds(), "editing": editing})))
}

/// Close the box and give the keyboard back to what had it.
fn close(ctx: &egui::Context, b: &BoxState) {
    set_box(None);
    match b.before {
        Some(id) => {
            focus::request(ctx, FocusTarget::Id(id));
        }
        None => ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        }),
    }
}

/// Said once to a screen reader, politely.
fn announce(ctx: &egui::Context, text: &str) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = *said != text;
    if fresh {
        *said = text.to_string();
    }
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-note-live"), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(said.clone());
    });
}

/// What the label adds after a note's words: done, and how many replies the agent wrote.
fn label_tail(n: &Note) -> String {
    let mut out = String::new();
    if n.done {
        out.push_str(&format!(" · {}", tl!("done")));
    }
    match n.replies.len() {
        0 => {}
        1 => out.push_str(&format!(" · {}", tl!("1 reply"))),
        k => out.push_str(&format!(" · {}", tlf!("{n} replies", n = k))),
    }
    out
}

/// The note's name in the access tree: its words, whether it is done, and the agent's last reply.
fn access_name(n: &Note) -> String {
    let mut out = format!("{}: {}", if n.done { tl!("Note, done") } else { tl!("Note") }, n.text);
    if let Some(last) = n.replies.last() {
        out.push_str(&format!(". {} {last}", tlf!("{n} agent replies, the last:", n = n.replies.len())));
    }
    out
}

/// A note's words cut to a label.
fn short(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= LABEL_CHARS {
        return one;
    }
    let cut: String = one.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The whole note for the hover: the words, then each answer.
fn hover_text(n: &Note, when: &str) -> String {
    let mut out = format!("{} · {when}\n{}", if n.done { tl!("Note, done") } else { tl!("Note for the agent") }, n.text);
    for r in &n.replies {
        out.push_str(&format!("\n{} {r}", tl!("Agent:")));
    }
    out
}

/// Hook, `hyprcut_timeline::over`: the notes on the timeline, then the box.
pub fn over(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, layout: &Layout) {
    if !enabled() {
        return;
    }
    let t = tokens();
    let color = note_color(app);
    let content = layout.content;
    let painter = ui.painter_at(content);
    let font = Tokens::ui(11.0);
    let mut open_note: Option<Note> = None;
    for n in note::notes(seq) {
        let x = layout.x_of(n.at);
        if x < content.min.x || x > content.max.x {
            continue;
        }
        let strong = if n.done { color.gamma_multiply(0.45) } else { color };
        painter.rect_filled(Rect::from_min_max(pos2(x - 0.5, content.min.y), pos2(x + 0.5, content.max.y)), 0.0, strong.gamma_multiply(0.6));
        let words = format!("{}{}", short(&n.text), label_tail(&n));
        let galley = painter.layout_no_wrap(words.clone(), font.clone(), if n.done { t.text_dim } else { t.text });
        let pill = Rect::from_min_size(pos2(x, content.min.y + 2.0), vec2(galley.size().x + 14.0, galley.size().y + 4.0));
        painter.rect_filled(pill, t.radius.min(4.0), t.panel_bg.gamma_multiply(0.92));
        painter.rect_filled(Rect::from_min_size(pill.min, vec2(3.0, pill.height())), 0.0, strong);
        painter.galley(pos2(pill.min.x + 9.0, pill.min.y + 2.0), galley, t.text);
        let key = format!("timeline.note.{}", n.id.0);
        let name = access_name(&n);
        let r = ui.interact(pill.intersect(content), egui::Id::unique(("hyprcut-note", n.id.0)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let when = timecode(seq, n.at);
        let r = r.on_hover_text(hover_text(&n, &when));
        app.auto.add_response(&key, &r, &name);
        if r.clicked() {
            open_note = Some(n);
        }
    }
    if let Some(n) = open_note {
        app.session.set_playhead(n.at);
        set_box(Some(BoxState {
            seq: app.session.state.active_sequence,
            at: n.at,
            draft: n.text.clone(),
            editing: Some(n.id.0),
            focus: true,
            before: ui.ctx().memory(|m| m.focused()),
        }));
    }
    comment_box(app, ui, seq, layout, color);
}

fn comment_box(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, layout: &Layout, color: Color32) {
    let Some(mut b) = open_box() else { return };
    if b.seq != app.session.state.active_sequence {
        set_box(None);
        return;
    }
    let t = tokens();
    let ctx = ui.ctx().clone();
    let content = layout.content;
    let x = layout.x_of(b.at).clamp(content.min.x, (content.max.x - BOX_W).max(content.min.x));
    let at = pos2(x, content.min.y + 22.0);
    let when = timecode(seq, b.at);
    let mut draft = b.draft.clone();
    let mut submitted = false;
    let mut escaped = false;
    let mut delete = false;
    let mut toggle_done = false;
    let editing = b.editing.and_then(|id| note::notes(seq).into_iter().find(|n| n.id.0 == id));
    egui::Area::new(egui::Id::unique("hyprcut-note-box")).order(egui::Order::Foreground).fixed_pos(at).show(&ctx, |ui| {
        egui::Frame::new().fill(t.panel_bg).stroke(egui::Stroke::new(1.5, color)).corner_radius(t.radius).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(BOX_W - 16.0);
            let title = if b.editing.is_some() { tlf!("Note at {time}", time = when) } else { tlf!("New note at {time}", time = when) };
            ui.label(egui::RichText::new(title).small().color(t.text_dim));
            let mut field = TextField::new(tl!("Note for the agent"), Bind::bound(&mut draft))
                .placeholder(tl!("What should the agent look at here?"))
                .submits()
                .sizing(Sizing::FillWidth)
                .automation_key("timeline.note.box");
            if b.focus {
                // asked again each pass until the caret is in: a measuring pass moves no focus
                field = field.request_focus(FocusRequest::Take);
            }
            let out = field.show(ui);
            if out.response.has_focus() {
                b.focus = false;
            }
            submitted = out.submitted;
            escaped = out.escaped;
            // the agent's answers, under his words, newest last
            if let Some(n) = &editing {
                for r in n.replies.iter().rev().take(3).rev() {
                    let line = format!("{} {r}", tl!("Agent:"));
                    ui.add(egui::Label::new(egui::RichText::new(line).small().color(t.text_dim)).wrap());
                }
                if n.replies.len() > 3 {
                    ui.label(egui::RichText::new(tlf!("and {n} earlier replies (hover the note)", n = n.replies.len() - 3)).small().color(t.text_faint));
                }
            }
            ui.horizontal(|ui| {
                let hint = if b.editing.is_some() { tl!("Enter saves · Esc leaves it · empty deletes") } else { tl!("Enter saves · Esc cancels") };
                ui.label(egui::RichText::new(hint).small().color(t.text_faint));
                if b.editing.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let word = tl!("Delete note");
                        let r = ui.small_button(word);
                        app.auto.add_response("timeline.note.delete", &r, word);
                        delete = r.clicked();
                        let word = if editing.as_ref().is_some_and(|n| n.done) { tl!("Open again") } else { tl!("Mark done") };
                        let r = ui.small_button(word);
                        app.auto.add_response("timeline.note.done", &r, word);
                        toggle_done = r.clicked();
                    });
                }
            });
        });
    });
    b.draft = draft.clone();
    if escaped {
        close(&ctx, &b);
        app.status(tl!("No note added").to_string());
        announce(&ctx, tl!("Note box closed, nothing changed"));
        return;
    }
    let words = draft.trim().to_string();
    let run = if toggle_done {
        editing.as_ref().map(|n| {
            let said = if n.done { tlf!("Note at {time} open again", time = when) } else { tlf!("Note at {time} done", time = when) };
            (note::DONE, json!({"note": n.anchor, "done": !n.done}), said)
        })
    } else if delete || (submitted && words.is_empty()) {
        b.editing.map(|id| (note::DELETE, json!({"note": id}), tlf!("Note at {time} deleted", time = when)))
    } else if submitted {
        Some(match b.editing {
            Some(id) => (note::EDIT, json!({"note": id, "text": words}), tlf!("Note at {time} saved", time = when)),
            None => (note::ADD, json!({"text": words, "time": b.at.0}), tlf!("Note at {time} saved", time = when)),
        })
    } else {
        None
    };
    if !(submitted || delete || toggle_done) {
        set_box(Some(b));
        return;
    }
    // AG-07 (A28): the box closes only once the note is saved, so a refused save keeps his words
    if let Some((id, params, said)) = run {
        match crate::menus::invoke(app, &ctx, id, params) {
            Ok(_) => {
                close(&ctx, &b);
                app.status(said.clone());
                announce(&ctx, &said);
            }
            Err(e) => {
                b.focus = true;
                set_box(Some(b));
                announce(&ctx, &e);
                app.status(e);
            }
        }
    } else {
        close(&ctx, &b);
    }
}
