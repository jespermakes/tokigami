//! Tokigami: the Script panel says where a script lives, names it where you see it, saves it with
//! Ctrl+S, and takes it out of the film or onto the timeline (Jesper Makes fork, 19 Dec 2026).
//!
//! A script is a project item: the film's save keeps it, there is no file of its own. The first
//! outside tester wrote one, saw "Untitled Script" and found no way to save or name it. So:
//!
//! - **Ctrl+S from the panel** saves the line being typed too ([`before_save`]): the row editor's
//!   text was only a project edit once the row was left, so the save wrote the script without it.
//!   The editor stays open. The status line says the script went with the film ([`saved_note`]).
//!   A quit commits the open line first, so the save prompt asks for it ([`commit_open`]).
//! - **Its name, in place:** a Rename button beside the script chooser, F2 (`hyprcut.script.rename`),
//!   and New asks for a name first. Enter keeps it, Escape leaves the old one ([`name_field`]).
//! - **Where it lives:** a quiet line under the toolbar, "Kept inside door.tokigami. Ctrl+S saves
//!   it with the film.", and whether the film has unsaved changes ([`where_line`]).
//! - **Out and onto the timeline:** Export as Text… (`hyprcut.script.exportText`, written on a
//!   worker) and Beats to Timeline (`hyprcut.script.beats`, Ctrl+Alt+B): the engine's
//!   `hyprcut_script` holds both.
//!
//! - **One script per film, mirrored to a file:** the film's script item is the truth. A
//!   picked or pasted text replaces it, Write here opens it. Every save writes it to
//!   `script/<name>.md` in the film folder on a worker ([`saved_note`]); when that file changed
//!   outside Tokigami since our last write, nothing is written and a card asks "Use the file's
//!   version?" ([`ask_card`]). Agents answer with `hyprcut.script.replace` or
//!   `hyprcut.script.mirror {"force": true}`.
//!
//! Hooks: `menus.rs` calls [`before_save`] and [`route`]; `script.rs` calls [`where_line`] and
//! [`name_new`]; `script/toolbar.rs` calls [`name_field`]; `hyprcut_save.rs` calls [`saved_note`];
//! `hyprcut_quit.rs` calls [`commit_open`].

use std::cell::RefCell;
use std::sync::Mutex;

use craft::host::{PickRequest, Picked};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::runtime::focus::FocusRequest;
use craft::ui::text::TextField;
use filmcraft_engine::hyprcut_script::{
    BEATS, EXPORT_TEXT, MIRROR, MirrorJob, Mirrored, PICK, RENAME, REPLACE, TEXT, WRITE, export_job, mirror_job, mirrored_json, read_script_file, take_text,
    write_export, write_mirror,
};
use filmcraft_project::ItemId;
use serde_json::{Value, json};

use super::{FileDialog, FilmcraftApp, PanelKind, command, document, finish_script_fields, open_editor};

/// The name field, while it is open.
#[derive(Clone, Debug)]
struct Naming {
    item: u64,
    text: String,
    /// The caret goes in on the next pass that shows the field.
    focus: bool,
    /// A new script: Enter or Escape goes on to its first line.
    then_write: bool,
}

thread_local! {
    static NAMING: RefCell<Option<Naming>> = const { RefCell::new(None) };
}

/// Exports written on a worker, waiting for the status line.
static DONE: Mutex<Vec<Result<Value, String>>> = Mutex::new(Vec::new());
/// Script files read on a worker, waiting to become a script: the job, the file's text and name.
static PICKED: Mutex<Vec<(u64, Result<(String, String), String>)>> = Mutex::new(Vec::new());

thread_local! {
    /// The way-in card was put aside for Help's practice script.
    static ASIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The script file changed outside Tokigami: the card asks which version to keep.
    static ASK: RefCell<Option<Ask>> = const { RefCell::new(None) };
    /// The card just came up: the caret goes to its first button and the live region speaks.
    static ASK_FRESH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A save asked for (any way: menu, key, control channel): the next frame after it lands writes
    /// the script file. `saved_note` takes it for worker saves.
    static SAVE_ASKED: std::cell::Cell<Option<()>> = const { std::cell::Cell::new(None) };
    /// Wakes the window when a worker finishes.
    static WAKE: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

/// Script files written on a worker: the job, what was written, and how it went.
static MIRRORED: Mutex<Vec<(u64, MirrorJob, Mirrored)>> = Mutex::new(Vec::new());

/// An outside edit waiting for an answer: the copy we meant to write and the file's own text.
#[derive(Clone, Debug)]
struct Ask {
    job: MirrorJob,
    file_text: String,
}

/// The saves that write the film, and so the scripts in it.
fn is_save(id: &str) -> bool {
    matches!(id, "file.save" | "file.saveAs" | "file.saveCopy" | "file.saveAll") || id == filmcraft_engine::hyprcut_filmcraft_copy::ID
}

/// The open script's item, `None` while Help's practice script shows.
fn open_item(app: &FilmcraftApp) -> Option<u64> {
    if app.ui.script.practicing { None } else { app.ui.script.item }
}

/// Hook, `quit`: the line being typed and an open name become edits, so the film has them and the
/// save prompt asks.
pub(crate) fn commit_open(app: &mut FilmcraftApp) {
    if crate::hyprcut::enabled() {
        commit_now(app);
    }
}

/// [`commit_open`] past the switch. The row editor stays open. True when anything changed.
fn commit_now(app: &mut FilmcraftApp) -> bool {
    let mut changed = commit_name(app);
    let Some(item) = open_item(app) else { return changed };
    let state = &app.ui.script;
    if let Some(line) = state.edit_line {
        let differs = document(app).and_then(|doc| doc.lines.iter().find(|row| row.id.0 == line).map(|row| row.text != app.ui.script.edit_text));
        if differs == Some(true) {
            let text = app.ui.script.edit_text.clone();
            changed |= command(app, "script.editLine", json!({"item": item, "line": line, "text": text})).is_some();
        }
    } else if state.edit_scene.is_some() || state.edit_page.is_some() {
        changed |= finish_script_fields(app);
    }
    changed
}

/// Hook, `menus::invoke` before the save: a save of the film takes the open line with it.
pub(crate) fn before_save(app: &mut FilmcraftApp, id: &str) {
    if crate::hyprcut::enabled() && is_save(id) {
        commit_now(app);
        // a copy goes elsewhere: the film's own folder keeps the script it had
        if id != "file.saveCopy" && id != filmcraft_engine::hyprcut_filmcraft_copy::ID {
            SAVE_ASKED.set(Some(()));
        }
    }
}

/// A save that did not come through `hyprcut_save` (the control channel's `engine.execute`):
/// once it landed, the script file is written as after any save.
fn mirror_after_landed(app: &mut FilmcraftApp) {
    if SAVE_ASKED.get().is_none() || filmcraft_engine::hyprcut_save::busy() {
        return;
    }
    SAVE_ASKED.set(None);
    // a save that failed leaves the film modified: nothing to mirror
    if !app.session.is_dirty() {
        mirror_after_save(app);
    }
}

/// Hook, `hyprcut_save` after the status says the film was saved: from the Script panel it says the
/// script went too.
pub(crate) fn saved_note(app: &mut FilmcraftApp) {
    if crate::hyprcut::enabled() {
        note_saved(app);
        SAVE_ASKED.set(None);
        mirror_after_save(app);
    }
}

/// Every save writes the film's script to its file, on a worker (rule 7: never on the UI thread).
fn mirror_after_save(app: &mut FilmcraftApp) {
    if let Some(job) = mirror_job(&app.session) {
        let _ = mirror_on_worker(job, false);
    }
}

fn wake() {
    WAKE.with_borrow(|w| {
        if let Some(ctx) = w {
            ctx.request_repaint();
        }
    });
}

/// Writes the file copy on a worker; [`poll`] reads how it went.
fn mirror_on_worker(job: MirrorJob, force: bool) -> Result<Value, String> {
    let id = filmcraft_engine::hyprcut_bg_job::start(MIRROR);
    let ctx = WAKE.with_borrow(Clone::clone);
    let path = job.path.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-script-mirror".into()).spawn(move || {
        let m = write_mirror(&job, force);
        filmcraft_engine::hyprcut_bg_job::finish(id, mirrored_json(&m));
        MIRRORED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((id, job, m));
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    });
    if let Err(e) = spawned {
        filmcraft_engine::hyprcut_bg_job::finish(id, Err(e.to_string()));
        return Err(tlf!("The script file was not written: {error}", error = e));
    }
    Ok(json!({"job": id, "running": true, "path": path}))
}

fn poll_mirrors(app: &mut FilmcraftApp) {
    let done: Vec<_> = std::mem::take(&mut *MIRRORED.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for (_, job, m) in done {
        match m {
            Mirrored::Written(_) | Mirrored::Same(_) => {}
            Mirrored::OutsideEdit { text, .. } => {
                ASK.set(Some(Ask { job, file_text: text }));
                ASK_FRESH.set(true);
                wake();
            }
            Mirrored::Failed(e) => app.status(tlf!("The script file was not written: {error}", error = e)),
        }
    }
}

/// The answer to the card: the file's words become the film's script (one undo step, saved with
/// the next Ctrl+S), or the film's script is written over the file.
fn answer(app: &mut FilmcraftApp, use_file: bool) -> Result<Value, String> {
    let Some(ask) = ASK.with_borrow(Clone::clone) else { return Err(tl!("No script file is waiting for an answer").to_string()) };
    ASK.set(None);
    if use_file {
        let r = app.session.execute(REPLACE, json!({"item": ask.job.item, "text": ask.file_text})).map_err(|e| e.to_string())?;
        app.status(tl!("The script now holds the file's version. Ctrl+S saves it with the film."));
        Ok(r)
    } else {
        let job = mirror_job(&app.session).unwrap_or(ask.job);
        app.status(tl!("Keeping the film's script: it goes over the file."));
        mirror_on_worker(job, true)
    }
}

/// The card: the script file changed outside Tokigami, which version stays?
fn ask_card(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some(ask) = ASK.with_borrow(Clone::clone) else { return };
    let fresh = ASK_FRESH.replace(false);
    let title = tl!("Use the file's version?");
    let path = ask.job.path.display().to_string();
    let what = tlf!("{path} changed outside Tokigami since the film last wrote it. The film still holds its own version.", path);
    let mut choice: Option<bool> = None;
    egui::Window::new(title)
        .id(egui::Id::unique("hyprcut-script-file-ask"))
        .default_width(520.0)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(what.as_str());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let file = ui.button(tl!("Use the File's Version"));
                app.auto.add_response("script.file.useFile", &file, tl!("Use the File's Version"));
                let film = ui.button(tl!("Keep the Film's"));
                app.auto.add_response("script.file.keepFilm", &film, tl!("Keep the Film's"));
                if fresh {
                    file.request_focus();
                }
                if file.clicked() {
                    choice = Some(true);
                } else if film.clicked() {
                    choice = Some(false);
                }
            });
        });
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-script-file-ask-live"), |node| {
        node.set_role(egui::accesskit::Role::Alert);
        node.set_live(if fresh { egui::accesskit::Live::Assertive } else { egui::accesskit::Live::Off });
        node.set_label(format!("{title}. {what}"));
    });
    if let Some(use_file) = choice
        && let Err(e) = answer(app, use_file)
    {
        app.status(e);
    }
}

fn note_saved(app: &mut FilmcraftApp) {
    if app.ui.focused != PanelKind::Script {
        return;
    }
    let names: Vec<String> = app.session.project.items.values().filter(|it| it.as_script().is_some()).map(|it| it.name.clone()).collect();
    let saved = app.ui.status.clone();
    app.ui.status = match names.as_slice() {
        [] => return,
        [name] => tlf!("{saved}, with the script \"{name}\" inside it", saved, name),
        _ => tlf!("{saved}, with its {count} scripts inside it", saved, count = names.len()),
    };
}

/// Hook, `script.rs` after New made a script: its name is asked first.
pub(crate) fn name_new(app: &mut FilmcraftApp) {
    if crate::hyprcut::enabled() {
        ask_name(app);
    }
}

/// The open script's name field, then its first line.
fn ask_name(app: &mut FilmcraftApp) {
    let Some(item) = open_item(app) else { return };
    // the first line opens once the name is given
    app.ui.script.edit_line = None;
    app.ui.script.focus_editor = false;
    NAMING.set(Some(Naming { item, text: String::new(), focus: true, then_write: true }));
}

fn open_naming(app: &mut FilmcraftApp, item: u64) {
    let text = app.session.project.item(ItemId(item)).map(|it| it.name.clone()).unwrap_or_default();
    NAMING.set(Some(Naming { item, text, focus: true, then_write: false }));
    app.status(tl!("Name the script: Enter keeps it, Escape leaves the old name"));
}

/// The name field's text becomes the script's name when it differs, or the field just
/// closes. A new script then goes on to its first line. True when the name changed.
fn commit_name(app: &mut FilmcraftApp) -> bool {
    let Some(n) = NAMING.with_borrow(Clone::clone) else { return false };
    NAMING.set(None);
    let name = n.text.trim().to_string();
    let old = app.session.project.item(ItemId(n.item)).map(|it| it.name.clone());
    let changed = !name.is_empty() && old.as_deref() != Some(name.as_str()) && command(app, RENAME, json!({"item": n.item, "name": name})).is_some();
    if changed {
        app.status(tlf!("Script named \"{name}\"", name));
    }
    if n.then_write {
        write_first_line(app, n.item);
    }
    changed
}

fn write_first_line(app: &mut FilmcraftApp, item: u64) {
    let first = app.session.project.item(ItemId(item)).and_then(|it| it.as_script()).and_then(|doc| doc.lines.first()).map(|line| line.id.0);
    if let Some(line) = first {
        app.ui.script.selected_lines = Some((line, line));
        open_editor(&mut app.ui.script, line, String::new(), Some(0));
    }
}

/// The script's name: a button that opens the name field in its place, or the field itself.
fn name_part(app: &mut FilmcraftApp, ui: &mut egui::Ui, item: u64) {
    let naming = NAMING.with_borrow(|n| n.clone().filter(|n| n.item == item));
    let Some(mut n) = naming else {
        let name = app.session.project.item(ItemId(item)).map(|it| it.name.clone()).unwrap_or_default();
        if Button::new(name).tooltip(tl!("Rename this script (F2)")).automation_key("script.rename").show(ui).clicked() {
            open_naming(app, item);
        }
        return;
    };
    let mut field =
        TextField::new(tl!("Script name"), Bind::bound(&mut n.text)).placeholder(tl!("Name this script, then Enter")).submits().automation_key("script.name");
    if n.focus {
        field = field.request_focus(FocusRequest::Take);
    }
    let out = field.show(ui);
    if out.response.has_focus() {
        n.focus = false;
    }
    if out.escaped {
        NAMING.set(None);
        app.status(tl!("The script keeps its name"));
        if n.then_write {
            write_first_line(app, n.item);
        }
        return;
    }
    let left = out.response.lost_focus() && !n.focus;
    NAMING.set(Some(n));
    if out.submitted || left {
        commit_name(app);
    }
}

/// Hook, `script.rs` under the toolbar: the script's name, where it lives, and the ways out of the
/// film.
pub(crate) fn where_line(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Some(item) = open_item(app) else { return };
    let film = app.session.path.as_deref().and_then(|p| std::path::Path::new(p).file_name()).map(|f| f.to_string_lossy().into_owned());
    let said = match (&film, app.session.is_dirty()) {
        (Some(file), false) => tlf!("Kept inside {file}, saved. Ctrl+S saves it with the film.", file),
        (Some(file), true) => tlf!("Kept inside {file}, not saved yet. Ctrl+S saves it with the film.", file),
        (None, _) => tl!("Kept inside this film, not saved yet. Ctrl+S asks where the film goes.").to_string(),
    };
    let mut run = None;
    let margin = egui::Margin::symmetric(6, 2);
    egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        Row::new().wrap(true).fill_width().show(ui, |ui, _| {
            name_part(app, ui, item);
            Text::new(said.clone()).shade(Shade::Muted).automation_key("script.where".to_owned()).show(ui);
        });
        Row::new().wrap(true).fill_width().show(ui, |ui, _| {
            if Button::new(tl!("Export as Text…")).tooltip(tl!("Write the script to a .txt file")).automation_key("script.exportText").show(ui).clicked() {
                run = Some(EXPORT_TEXT);
            }
            if Button::new(tl!("Beats to Timeline"))
                .tooltip(tl!("Each line, or each scene, as a marker on the timeline from the playhead (Ctrl+Alt+B)"))
                .enabled(app.session.active_sequence().is_some())
                .automation_key("script.beats")
                .show(ui)
                .clicked()
            {
                run = Some(BEATS);
            }
        });
    });
    if let Some(id) = run {
        let ctx = ui.ctx().clone();
        if let Err(e) = crate::menus::invoke(app, &ctx, id, json!({"item": item})) {
            app.status(e);
        }
    }
}

/// Hook, `script.rs` in place of the document: with no script in the film, the ways one comes in,
/// as Record's intro card has them (Jesper likes that card): Pick a file (P), Paste (Ctrl+V), Write
/// here (N). True when it drew, so the panel shows nothing else under it.
pub(crate) fn way_in(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> bool {
    if !crate::hyprcut::enabled() || ASIDE.get() || app.session.project.items.values().any(|it| it.as_script().is_some()) {
        return false;
    }
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, egui::Sense::hover());
    let p = ui.painter_at(area);
    let x = area.min.x + 24.0;
    let width = (area.width() - 48.0).clamp(120.0, 460.0);
    let mut y = area.min.y + 24.0;
    let text = |p: &egui::Painter, y: &mut f32, words: &str, font: egui::FontId, color: egui::Color32, gap: f32| {
        let g = p.layout(words.to_string(), font, color, width);
        let h = g.size().y;
        p.galley(egui::pos2(x, *y), g, color);
        *y += h + gap;
    };
    text(&p, &mut y, tl!("Bring in your script"), crate::hyprcut::Tokens::semibold(20.0), pal.text, 10.0);
    text(
        &p,
        &mut y,
        tl!("This film has no script yet. It lives inside the film, and Ctrl+S saves it with the film."),
        crate::hyprcut::Tokens::ui(14.0),
        pal.soft,
        18.0,
    );
    let ways: [(&str, &str, &str, bool); 3] = [
        (tl!("Pick a script file"), "P", "script.way.pick", true),
        (tl!("Paste it"), "Ctrl+V", "script.way.paste", false),
        (tl!("Write it here"), "N", "script.way.write", false),
    ];
    let mut hit = None;
    for (label, key, id, primary) in ways {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, 46.0));
        let resp = ui.interact(r, egui::Id::unique(("hc-script-way", id)), egui::Sense::click());
        app.auto.add(id, r, label);
        let resp = crate::hyprcut_widgets::accessible_name(resp, format!("{label} ({key})"));
        let lit = resp.hovered() || resp.has_focus();
        if primary {
            p.rect_filled(r, 0.0, pal.accent);
        } else {
            p.rect_stroke(r, 0.0, egui::Stroke::new(if lit { 2.0 } else { 1.0 }, if lit { pal.text } else { pal.dim }), egui::StrokeKind::Inside);
        }
        if primary && resp.has_focus() {
            p.rect_stroke(r, 0.0, egui::Stroke::new(2.0, pal.text), egui::StrokeKind::Inside);
        }
        let fg = if primary { crate::hyprcut_brand::INK_ON_SEAL_RED } else { pal.text };
        p.text(egui::pos2(r.min.x + 18.0, r.center().y), egui::Align2::LEFT_CENTER, label, crate::hyprcut::Tokens::semibold(16.0), fg);
        p.text(egui::pos2(r.max.x - 18.0, r.center().y), egui::Align2::RIGHT_CENTER, key, crate::hyprcut::Tokens::mono(14.0), fg);
        if resp.clicked() {
            hit = Some(id);
        }
        y += 56.0;
    }
    y += 6.0;
    text(
        &p,
        &mut y,
        tl!("A .txt or .md file, one line per beat. A line starting with ## begins a chapter for Record."),
        crate::hyprcut::Tokens::ui(13.0),
        pal.dim,
        14.0,
    );
    let aside = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width.min(300.0), 22.0));
    let resp = ui.interact(aside, egui::Id::unique("hc-script-way-aside"), egui::Sense::click());
    let label = tl!("Or try Help's practice script first");
    app.auto.add("script.way.aside", aside, label);
    let resp = crate::hyprcut_widgets::accessible_name(resp, label);
    let col = if resp.hovered() || resp.has_focus() { pal.text } else { pal.soft };
    p.text(aside.left_center(), egui::Align2::LEFT_CENTER, label, crate::hyprcut::Tokens::ui(13.0), col);
    if resp.clicked() {
        hit = Some("script.way.aside");
    }
    match hit {
        Some("script.way.pick") => {
            if let Err(e) = crate::menus::invoke(app, &ctx, PICK, json!({})) {
                app.status(e);
            }
        }
        Some("script.way.paste") => {
            app.ui.focused = PanelKind::Script;
            if let Err(e) = crate::menus::invoke(app, &ctx, "edit.paste", json!({})) {
                app.status(e);
            }
        }
        Some("script.way.write") => {
            if let Err(e) = crate::menus::invoke(app, &ctx, WRITE, json!({})) {
                app.status(e);
            }
        }
        Some(_) => ASIDE.set(true),
        None => {}
    }
    true
}

/// `m:ss` for the status line.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Hook, every frame (`hyprcut_quit::close_path`): picked files become the script, exports and
/// script files report, and the outside-edit card shows while it waits.
pub(crate) fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if crate::hyprcut::enabled() {
        WAKE.with_borrow_mut(|w| {
            if w.is_none() {
                *w = Some(ctx.clone());
            }
        });
        poll_exports(app);
        mirror_after_landed(app);
        poll_mirrors(app);
        ask_card(app, ctx);
    }
}

fn poll_exports(app: &mut FilmcraftApp) {
    let picked: Vec<_> = std::mem::take(&mut *PICKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for (job, read) in picked {
        let answer = read.and_then(|(text, name)| take_text(&mut app.session, &text, &name).map_err(|e| e.to_string()));
        match &answer {
            Ok(v) => {
                super::tabs::activate(app, v["item"].as_u64());
                let name = v["item"].as_u64().and_then(|i| app.session.project.item(ItemId(i))).map(|it| it.name.clone()).unwrap_or_default();
                app.status(tlf!("The script \"{name}\" is in the film. Ctrl+S saves it.", name));
            }
            Err(e) => app.status(tlf!("The script was not brought in: {error}", error = e)),
        }
        filmcraft_engine::hyprcut_bg_job::finish(job, answer);
    }
    let done: Vec<_> = std::mem::take(&mut *DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for r in done {
        match r {
            Ok(v) => app.status(tlf!("Script exported to {path}", path = v["path"].as_str().unwrap_or_default())),
            Err(e) => app.status(tlf!("The script was not exported: {error}", error = e)),
        }
    }
}

/// Hook, `menus::invoke`: the script commands in the window. No item means the open script; no name
/// opens the name field; no path asks where the text goes; a path is written on a worker.
pub(crate) fn route(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if crate::hyprcut::enabled() && matches!(id, RENAME | TEXT | EXPORT_TEXT | BEATS | WRITE | PICK | MIRROR | REPLACE) {
        route_now(app, ctx, id, params)
    } else {
        None
    }
}

/// [`route`] past the switch.
fn route_now(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    let mut params = if params.is_object() { params.clone() } else { json!({}) };
    // F2 belongs to the Script panel: elsewhere it says so instead of renaming a script out of sight
    if id == RENAME && params.get("name").is_none() && !app.engine_call && app.ui.focused != PanelKind::Script {
        return Some(Err(tl!("F2 renames the script in the Script panel").to_string()));
    }
    match id {
        // the drive is touched on a worker; a forced write or a new text answers the card
        MIRROR => {
            let force = params.get("force").and_then(Value::as_bool).unwrap_or(false);
            if force {
                ASK.set(None);
            }
            let Some(job) = mirror_job(&app.session) else {
                return Some(Err(tl!("No script file to write: the film needs a folder (save it) and a script with words").to_string()));
            };
            return Some(mirror_on_worker(job, force));
        }
        REPLACE => {
            ASK.set(None);
            return None;
        }
        WRITE if !app.engine_call => return Some(write_here(app, &params)),
        PICK if params.get("path").is_some() => return Some(pick_on_worker(ctx, params["path"].as_str().unwrap_or_default().to_string())),
        PICK if !app.engine_call => return Some(ask_for_file(app, ctx)),
        WRITE | PICK => return None,
        _ => {}
    }
    if params.get("item").is_none()
        && let Some(item) = open_item(app)
    {
        params["item"] = json!(item);
        let here = route_now(app, ctx, id, &params);
        return Some(here.unwrap_or_else(|| crate::menus::invoke(app, ctx, id, params)));
    }
    match id {
        RENAME if params.get("name").is_none() && !app.engine_call => {
            let Some(item) = params.get("item").and_then(Value::as_u64) else {
                return Some(Err(tl!("Open a script in the Script panel to rename it").to_string()));
            };
            open_naming(app, item);
            ctx.request_repaint();
            Some(Ok(json!({"naming": item})))
        }
        EXPORT_TEXT if params.get("path").is_none() && !app.engine_call => Some(ask_where(app, ctx, params)),
        EXPORT_TEXT if params.get("path").is_some() => Some(export_on_worker(app, ctx, &params)),
        BEATS if !app.engine_call => Some(beats_said(app, params)),
        _ => None,
    }
}

/// Hook, the toolbar's New and Import Text… (`script.rs`): one script per film. Import
/// picks a file that replaces the film's script (read on a worker); New opens the film's script
/// when it has one. True when the action was taken here.
pub(crate) fn toolbar(app: &mut FilmcraftApp, ctx: &egui::Context, import: bool, ours: bool) -> bool {
    if !crate::hyprcut::enabled() || !ours {
        return false;
    }
    one_script(app, ctx, import)
}

fn one_script(app: &mut FilmcraftApp, ctx: &egui::Context, import: bool) -> bool {
    if import {
        let _ = ask_for_file(app, ctx);
        return true;
    }
    let Some(item) = filmcraft_engine::hyprcut_script::film_script(&app.session).map(|it| it.id.0) else { return false };
    super::tabs::activate(app, Some(item));
    app.status(tl!("A film keeps one script, and this is it. Import Text… replaces it with a file."));
    true
}

/// Write here (N): a new script, its name asked first, then its first line.
fn write_here(app: &mut FilmcraftApp, params: &Value) -> Result<Value, String> {
    let r = app.session.execute(WRITE, params.clone()).map_err(|e| e.to_string())?;
    ASIDE.set(false);
    super::tabs::activate(app, r["item"].as_u64());
    // the film's one script opens as it is; a new one asks its name first
    if r["existing"] != true {
        ask_name(app);
    }
    Ok(r)
}

/// Pick a file (P): the file dialog, for a `.txt` or `.md`.
fn ask_for_file(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let ctx = ctx.clone();
    app.pick_ui_file_dialog(FileDialog::open_file(tl!("Script"), &["txt", "md"]), move |_, paths| {
        if let Some(path) = paths.into_iter().next() {
            let _ = pick_on_worker(&ctx, path);
        }
    });
    Ok(json!({"dialog": "pick"}))
}

/// The file is read on a worker (it may sit on a slow drive); the script is made on the next frame.
fn pick_on_worker(ctx: &egui::Context, path: String) -> Result<Value, String> {
    let job = filmcraft_engine::hyprcut_bg_job::start(PICK);
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("hyprcut-script-pick".into())
        .spawn(move || {
            let read = read_script_file(&path);
            PICKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((job, read));
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(json!({"job": job, "running": true}))
}

/// Beats to Timeline from a key or a button: the status line says what landed.
fn beats_said(app: &mut FilmcraftApp, params: Value) -> Result<Value, String> {
    let r = app.session.execute(BEATS, params).map_err(|e| e.to_string())?;
    let count = r["beats"].as_array().map_or(0, Vec::len);
    let start = r["beats"][0]["seconds"].as_f64().unwrap_or_default();
    let end = r["end"].as_f64().unwrap_or_default();
    app.status(tlf!("{count} beats on the timeline as markers, {start} to {end}. Ctrl+Z takes them away.", count, start = clock(start), end = clock(end)));
    Ok(r)
}

fn ask_where(app: &mut FilmcraftApp, ctx: &egui::Context, params: Value) -> Result<Value, String> {
    let name = params
        .get("item")
        .and_then(Value::as_u64)
        .and_then(|i| app.session.project.item(ItemId(i)))
        .map_or_else(|| tl!("Script").to_string(), |it| it.name.clone());
    let request = PickRequest::save("script").file_name(format!("{name}.txt")).filter(tl!("Text"), &["txt"]).save_as(true);
    let ctx2 = ctx.clone();
    app.pick_save(ctx, request, "/scripts", move |app, picked| {
        let Picked::Saved { path, .. } = picked else { return };
        let mut params = params;
        params["path"] = json!(path.to_string_lossy());
        if let Err(e) = crate::menus::invoke(app, &ctx2, EXPORT_TEXT, params) {
            app.status(e);
        }
    })
}

/// The text is read here; the file is written on a worker, so the window never waits on a drive.
fn export_on_worker(app: &mut FilmcraftApp, ctx: &egui::Context, params: &Value) -> Result<Value, String> {
    let (path, text, name) = export_job(&app.session, params).map_err(|e| e.to_string())?;
    let job = filmcraft_engine::hyprcut_bg_job::start(EXPORT_TEXT);
    let ctx = ctx.clone();
    let to = path.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-script-export".into()).spawn(move || {
        let r = write_export(&to, &text, &name);
        filmcraft_engine::hyprcut_bg_job::finish(job, r.clone());
        DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(r);
        ctx.request_repaint();
    });
    if let Err(e) = spawned {
        filmcraft_engine::hyprcut_bg_job::finish(job, Err(e.to_string()));
        return Err(tlf!("The script was not exported: {error}", error = e));
    }
    app.status(tlf!("Exporting the script to {path}…", path));
    Ok(json!({"job": job, "running": true, "path": path}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo film saved at a fresh path, with a new script open in the panel and the panel focused.
    fn app_with_script(tag: &str) -> (FilmcraftApp, std::path::PathBuf, u64, u64) {
        let dir = std::env::temp_dir().join(format!("hc-ui-script-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut session = filmcraft_engine::Session::default();
        session.execute("file.openDemoProject", json!({})).unwrap();
        let path = dir.join("film.fcproj");
        session.execute("file.saveAs", json!({"path": path.to_string_lossy()})).unwrap();
        let mut app = FilmcraftApp::new(session, &egui::Context::default());
        let item = app.session.execute("script.create", json!({"name": "Untitled Script"})).unwrap()["item"].as_u64().unwrap();
        app.session.execute("file.save", json!({})).unwrap();
        super::super::tabs::activate(&mut app, Some(item));
        app.ui.focused = PanelKind::Script;
        let line = app.session.project.item(ItemId(item)).and_then(|it| it.as_script()).and_then(|d| d.lines.first()).unwrap().id.0;
        (app, dir, item, line)
    }

    /// The bug the first outside tester met: Ctrl+S wrote the film without the line still being
    /// typed. Now the line is in the file, the row stays open, and the status names the script.
    #[test]
    fn ctrl_s_saves_the_line_being_typed_keeps_it_open_and_says_the_script_went_too() {
        let (mut app, dir, _, line) = app_with_script("save");
        open_editor(&mut app.ui.script, line, "Open on the workbench.".into(), None);
        let ctx = egui::Context::default();
        // `before_save` is this behind the skin's switch, which tests leave off
        assert!(commit_now(&mut app));
        crate::menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
        crate::hyprcut_save::finish_all(&mut app);
        note_saved(&mut app);
        let written = std::fs::read_to_string(dir.join("film.fcproj")).unwrap();
        assert!(written.contains("Open on the workbench."), "the line being typed is in the saved film");
        assert_eq!(app.ui.script.edit_line, Some(line), "the row stays open for more writing");
        assert!(!app.session.is_dirty());
        assert!(app.ui.status.contains("Untitled Script"), "the status says the script went too: {}", app.ui.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Quitting with a line still open: it becomes an edit, so the save prompt asks for it.
    #[test]
    fn a_quit_makes_the_open_line_an_unsaved_change() {
        let (mut app, dir, _, line) = app_with_script("quit");
        assert!(!app.session.is_dirty());
        open_editor(&mut app.ui.script, line, "It hangs again, square.".into(), None);
        assert!(commit_now(&mut app));
        assert!(app.session.is_dirty(), "the film now asks to be saved");
        assert!(!commit_now(&mut app), "a second time there is nothing new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2 opens the name field only from the Script panel; the field's Enter renames the item.
    #[test]
    fn f2_names_the_script_from_the_script_panel_only() {
        let (mut app, dir, item, _) = app_with_script("name");
        let ctx = egui::Context::default();
        app.ui.focused = PanelKind::Timeline;
        let f2 = |app: &mut FilmcraftApp| route_now(app, &ctx, RENAME, &json!({})).expect("taken by the window");
        assert!(f2(&mut app).is_err(), "F2 on the timeline renames no script out of sight");
        app.ui.focused = PanelKind::Script;
        f2(&mut app).unwrap();
        NAMING.with_borrow_mut(|n| n.as_mut().expect("the name field is open").text = "Promo beats".into());
        assert!(commit_name(&mut app));
        assert_eq!(app.session.project.item(ItemId(item)).unwrap().name, "Promo beats");
        assert!(NAMING.with_borrow(Option::is_none), "the field closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Write here (N) makes a script, opens it and asks for its name before the first line.
    #[test]
    fn write_here_opens_the_films_script_or_a_new_one_named_first() {
        let (mut app, dir, first, _) = app_with_script("write");
        let ctx = egui::Context::default();
        let scripts = |app: &FilmcraftApp| app.session.project.items.values().filter(|it| it.as_script().is_some()).count();
        // one script per film: with one there, Write here opens it as it is
        let r = route_now(&mut app, &ctx, WRITE, &json!({})).expect("taken by the window").unwrap();
        assert_eq!(r["item"].as_u64(), Some(first));
        assert_eq!(scripts(&app), 1, "no second script");
        assert!(NAMING.with_borrow(Option::is_none), "an existing script keeps its name");
        // the toolbar's New does the same; with no script it is left to the panel's own New
        super::super::tabs::activate(&mut app, None);
        assert!(one_script(&mut app, &ctx, false), "New opens the film's script");
        assert_eq!((app.ui.script.item, scripts(&app)), (Some(first), 1));
        // a film with no script: a new one, its name asked first
        std::sync::Arc::make_mut(&mut app.session.project).items.remove(&ItemId(first));
        let r = route_now(&mut app, &ctx, WRITE, &json!({})).expect("taken by the window").unwrap();
        let item = r["item"].as_u64().unwrap();
        assert_eq!(scripts(&app), 1);
        assert_eq!(app.ui.script.item, Some(item), "the new script is the one shown");
        std::sync::Arc::make_mut(&mut app.session.project).items.remove(&ItemId(item));
        assert!(!one_script(&mut app, &ctx, false), "no script: the panel's own New makes one");
        assert!(NAMING.with_borrow(|n| n.as_ref().is_some_and(|n| n.item == item && n.then_write)), "its name is asked first");
        NAMING.set(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pick a file (P) with a path: read on a worker, the script made on the next frame's poll, the
    /// job answered with it.
    #[test]
    fn a_picked_file_becomes_the_shown_script_on_the_next_poll() {
        let (mut app, dir, _, _) = app_with_script("pick");
        let ctx = egui::Context::default();
        let file = dir.join("promo.md");
        std::fs::write(&file, "Open on the workbench.\nIt hangs again, square.\n").unwrap();
        let r = route_now(&mut app, &ctx, PICK, &json!({"path": file.to_string_lossy()})).expect("taken").unwrap();
        let job = r["job"].as_u64().unwrap();
        let t0 = std::time::Instant::now();
        while filmcraft_engine::hyprcut_bg_job::running(job) {
            poll_exports(&mut app);
            assert!(t0.elapsed() < std::time::Duration::from_secs(10), "the pick never landed");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let shown = app.ui.script.item.and_then(|i| app.session.project.item(ItemId(i))).map(|it| it.name.clone());
        assert_eq!(shown.as_deref(), Some("promo"), "the picked script is shown, named after its file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Waits for the one mirror worker just started, and takes its result as the next frame would.
    fn mirror_landed(app: &mut FilmcraftApp) {
        let t0 = std::time::Instant::now();
        while MIRRORED.lock().unwrap().is_empty() {
            assert!(t0.elapsed() < std::time::Duration::from_secs(10), "the script file never landed");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        poll_mirrors(app);
    }

    /// A save writes the script to script/<name>.md; an edit made outside Tokigami is never
    /// written over: the card asks, and the file's version or the film's wins only on an answer.
    #[test]
    fn a_save_writes_the_script_file_and_an_outside_edit_is_asked_about() {
        let (mut app, dir, item, _) = app_with_script("mirror");
        app.session.execute(REPLACE, json!({"item": item, "text": "Open on the workbench."})).unwrap();
        app.session.execute("clip.rename", json!({"item": item, "name": "Promo"})).unwrap();
        mirror_after_save(&mut app);
        mirror_landed(&mut app);
        let file = dir.join("script").join("Promo.md");
        let words = |f: &std::path::Path| std::fs::read_to_string(f).unwrap();
        assert!(words(&file).contains("workbench"), "the save wrote the script's file");
        assert!(ASK.with_borrow(Option::is_none));

        // the film changes and saves again: our own file is simply brought up to date
        app.session.execute(REPLACE, json!({"item": item, "text": "Open on the workbench.\nIt hangs again."})).unwrap();
        mirror_after_save(&mut app);
        mirror_landed(&mut app);
        assert!(words(&file).contains("hangs again"));

        // someone edits the file in another editor, then the film saves: nothing written, the card asks
        std::fs::write(&file, "Open on the barn door.\n").unwrap();
        app.session.execute(REPLACE, json!({"item": item, "text": "Open on the workbench.\nIt hangs, square."})).unwrap();
        mirror_after_save(&mut app);
        mirror_landed(&mut app);
        assert_eq!(words(&file), "Open on the barn door.\n", "an outside edit is never written over");
        assert!(ASK.with_borrow(Option::is_some), "the card asks which version stays");

        // the file's version: it becomes the script, the file is left as it is
        answer(&mut app, true).unwrap();
        let text = filmcraft_engine::hyprcut_script::plain_text(app.session.project.item(ItemId(item)).unwrap().as_script().unwrap());
        assert!(text.contains("barn door") && !text.contains("square"));
        mirror_after_save(&mut app);
        mirror_landed(&mut app);
        assert!(ASK.with_borrow(Option::is_none), "the same words are no edit: no second ask");

        // another outside edit, and this time the film's version is kept: it goes over the file
        std::fs::write(&file, "Something else.\n").unwrap();
        mirror_after_save(&mut app);
        mirror_landed(&mut app);
        assert!(ASK.with_borrow(Option::is_some));
        answer(&mut app, false).unwrap();
        mirror_landed(&mut app);
        assert!(words(&file).contains("barn door"), "the film's script went over the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A save from the control channel (`hc run file.save`) skips the window's save worker; the
    /// script file is still written once it landed, and a failed save writes nothing.
    #[test]
    fn a_save_from_the_control_channel_writes_the_script_file_too() {
        let (mut app, dir, item, _) = app_with_script("ctl");
        app.session.execute(REPLACE, json!({"item": item, "text": "Open on the workbench."})).unwrap();
        let file = dir.join("script").join("Untitled Script.md");
        SAVE_ASKED.set(Some(()));
        mirror_after_landed(&mut app);
        assert!(MIRRORED.lock().unwrap().is_empty() && !file.exists(), "not saved yet: nothing written");
        SAVE_ASKED.set(Some(()));
        app.session.execute("file.save", json!({})).unwrap();
        mirror_after_landed(&mut app);
        mirror_landed(&mut app);
        assert!(std::fs::read_to_string(&file).unwrap().contains("workbench"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
