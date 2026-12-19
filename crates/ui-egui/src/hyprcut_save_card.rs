// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: a failed save stays on screen until he acts (improvement spec RE-05).
//!
//! A failed save was one status line, and the next status (a running agent rewrites it every
//! frame) erased it: the film looked saved and was not. Now the failure raises a card that says
//! plainly what happened and what to do, and stays until he saves the film or closes the card.
//! The film stays unsaved (the title keeps its mark) and every change is still in it.
//!
//! Hooks: [`crate::hyprcut_save`] raises the card on a failed save and clears it on a good one;
//! `app/frame.rs` draws it ([`show`]); `menus::invoke_command` answers [`COMMAND`].
//! Command `hyprcut.saveProblem` answers the card's state; `{"open": false}` closes it.
//! Automation ids: `saveProblem.saveAs`, `saveProblem.retry`, `saveProblem.close`, and after a
//! refusal because the file changed on disk (RE-04) `saveProblem.keepMine`, `saveProblem.takeTheirs`.

use std::cell::{Cell, RefCell};

use filmcraft_engine::hyprcut_save::Kind;
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The command id.
pub const COMMAND: &str = "hyprcut.saveProblem";

#[derive(Clone, Debug)]
struct Card {
    kind: Kind,
    path: String,
    error: String,
}

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    /// The card was raised since it was last drawn: its first button takes the keyboard and a
    /// screen reader hears it once.
    static FRESH: Cell<bool> = const { Cell::new(false) };
}

/// A save of `kind` to `path` failed with `error`: show the card (a newer failure replaces an
/// older one).
pub fn raise(kind: Kind, path: &str, error: &str) {
    CARD.set(Some(Card { kind, path: path.to_string(), error: error.to_string() }));
    FRESH.set(true);
}

/// A save of `kind` to `path` landed. A good Save or Save As of the film clears the card; a copy
/// clears only a failed copy to the same file, since the film itself is still unsaved.
pub fn saved(kind: Kind, path: &str) {
    CARD.with_borrow_mut(|card| {
        let clears = card.as_ref().is_some_and(|c| match kind {
            Kind::Save | Kind::SaveAs => true,
            Kind::Copy => c.kind == Kind::Copy && c.path == path,
        });
        if clears {
            *card = None;
        }
    });
}

/// Whether the card is up.
pub fn is_open() -> bool {
    CARD.with_borrow(Option::is_some)
}

fn close() {
    CARD.set(None);
}

/// What the card says: (title, what happened, what to do).
fn words(card: &Card) -> (String, String, String) {
    let (path, error) = (&card.path, &card.error);
    if changed(card) {
        return (
            tl!("The film changed on disk").to_string(),
            tlf!("Someone else saved {path} while you had it open (an agent's command line edit, or another program). Nothing was written, so their change is still there.", path),
            tl!("Keep Mine saves your film over theirs. Take Theirs opens the file as it is now; your unsaved changes are kept as an auto-save version first. Save As keeps both.").to_string(),
        );
    }
    match card.kind {
        Kind::Save => (
            tl!("The film was not saved").to_string(),
            tlf!("Tokigami could not write {path}: {error}", path, error),
            tl!("Your film is still open with every change in it. Save it somewhere else with Save As, or fix the folder and try again.").to_string(),
        ),
        Kind::SaveAs => (
            tl!("The film was not saved").to_string(),
            tlf!("Tokigami could not write {path}: {error}", path, error),
            tl!("Your film is still open with every change in it, under its old name. Pick another place with Save As, or fix the folder and try again.")
                .to_string(),
        ),
        Kind::Copy => (
            tl!("The copy was not saved").to_string(),
            tlf!("Tokigami could not write {path}: {error}", path, error),
            tl!("Your film is as it was. Pick another place for the copy, or fix the folder and try again.").to_string(),
        ),
    }
}

/// The save was refused because the file changed on disk (RE-04).
fn changed(card: &Card) -> bool {
    card.error.contains(filmcraft_engine::hyprcut_disk::CHANGED)
}

/// The command to try the same save again, with its params.
fn retry(card: &Card) -> (&'static str, Value) {
    match card.kind {
        Kind::Save => ("file.save", json!({})),
        kind => (kind.command(), json!({"path": card.path})),
    }
}

/// Hook, `menus::invoke_command`: [`COMMAND`] answers the card; `{"open": false}` closes it.
/// After a refusal because the file changed on disk, `{"keepMine": true}` saves over it and
/// `{"takeTheirs": true}` opens the file as it is now (unsaved changes kept as an auto-save first).
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    let card = CARD.with_borrow(Clone::clone);
    let flag = |k: &str| params.get(k).and_then(Value::as_bool) == Some(true);
    if flag("keepMine") || flag("takeTheirs") {
        let Some(card) = card.filter(changed) else {
            return Some(Err(tl!("No save was refused because the file changed on disk.").to_string()));
        };
        let (cmd, p) = if flag("keepMine") {
            filmcraft_engine::hyprcut_disk::forget(&card.path);
            retry(&card)
        } else {
            ("file.open", json!({"path": card.path, "force": true}))
        };
        close();
        if let Err(e) = crate::menus::invoke_command(app, ctx, cmd, p) {
            raise(card.kind, &card.path, &e);
            return Some(Err(e));
        }
        return Some(Ok(state()));
    }
    if params.get("open").and_then(Value::as_bool) == Some(false) {
        close();
    }
    Some(Ok(state()))
}

/// What the card shows, for the control channel and tests.
pub fn state() -> Value {
    match CARD.with_borrow(Clone::clone) {
        Some(card) => {
            let (title, what, todo) = words(&card);
            json!({"open": true, "save": card.kind.command(), "path": card.path, "error": card.error, "title": title, "what": what, "todo": todo})
        }
        None => json!({"open": false}),
    }
}

/// Hook, `app/frame.rs`: the card, while it is up.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Some(card) = CARD.with_borrow(Clone::clone) else { return };
    let fresh = FRESH.replace(false);
    let (title, what, todo) = words(&card);
    let pal = crate::hyprcut::palette();
    let mut run: Option<(&'static str, Value)> = None;
    let mut shut = false;
    egui::Window::new(title.as_str())
        .id(egui::Id::unique("hyprcut-save-problem"))
        .default_width(520.0)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(egui::RichText::new(what.as_str()).color(pal.warn));
            ui.add_space(6.0);
            ui.label(todo.as_str());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = if card.kind == Kind::Copy { tl!("Save a Copy As…") } else { tl!("Save As…") };
                let save_as = ui.button(label);
                app.auto.add_response("saveProblem.saveAs", &save_as, label);
                if save_as.clicked() {
                    // without a path both open the file dialog
                    run = Some((if card.kind == Kind::Copy { "file.saveCopy" } else { "file.saveAs" }, json!({})));
                }
                if changed(&card) {
                    let mine = ui.button(tl!("Keep Mine"));
                    app.auto.add_response("saveProblem.keepMine", &mine, tl!("Keep Mine"));
                    if mine.clicked() {
                        run = Some((COMMAND, json!({"keepMine": true})));
                    }
                    let theirs = ui.button(tl!("Take Theirs"));
                    app.auto.add_response("saveProblem.takeTheirs", &theirs, tl!("Take Theirs"));
                    if theirs.clicked() {
                        run = Some((COMMAND, json!({"takeTheirs": true})));
                    }
                } else {
                    let again = ui.button(tl!("Try Again"));
                    app.auto.add_response("saveProblem.retry", &again, tl!("Try Again"));
                    if again.clicked() {
                        run = Some(retry(&card));
                    }
                }
                let c = ui.button(tl!("Close"));
                app.auto.add_response("saveProblem.close", &c, tl!("Close"));
                shut = c.clicked();
                if fresh {
                    save_as.request_focus();
                }
            });
        });
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-save-problem-live"), |node| {
        node.set_role(egui::accesskit::Role::Alert);
        node.set_live(if fresh { egui::accesskit::Live::Assertive } else { egui::accesskit::Live::Off });
        node.set_label(format!("{title}. {what} {todo}"));
    });
    if shut {
        close();
    }
    if let Some((id, params)) = run {
        // the card stays until the save lands: a second failure replaces it, a good save clears it
        if let Err(e) = crate::menus::invoke_command(app, ctx, id, params) {
            raise(card.kind, &card.path, &e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_good_save_clears_the_card_and_a_good_copy_does_not() {
        raise(Kind::Save, "/mnt/a/film.tokigami", "permission denied");
        saved(Kind::Copy, "/mnt/a/copy.tokigami");
        assert!(is_open(), "the film itself is still unsaved");
        saved(Kind::Save, "/mnt/a/film.tokigami");
        assert!(!is_open());
        raise(Kind::Copy, "/mnt/a/copy.tokigami", "disk full");
        saved(Kind::Copy, "/mnt/a/copy.tokigami");
        assert!(!is_open());
    }
}
