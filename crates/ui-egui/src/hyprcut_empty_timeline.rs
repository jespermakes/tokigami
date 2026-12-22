//! Tokigami: the timeline with no sequence open (Jesper Makes fork).
//!
//! Stock offers its demo project there and says "(no sequences)" even when the film has some, so
//! after Close (which closes the timeline, not the film) he saw his film's 293 clips and a timeline
//! that claimed nothing existed. Tokigami has no demo project (Jesper, 17 Dec 2026: people's own
//! footage goes straight in). This names the open film, offers its sequences, and says what a
//! drop does. Hooks: `panels::timeline::empty::show` and the Timeline group's title in `dock_ui`.

use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::{Shade, Text};
use serde_json::json;

use crate::FilmcraftApp;

/// The most sequences offered as buttons; with more, the line points at the project panel.
const MOST: usize = 3;

/// The open film's name, from its file, when it has been saved.
fn film(app: &FilmcraftApp) -> Option<String> {
    let path = app.session.path.as_deref()?;
    std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned())
}

/// The film's sequences, oldest first: (id, name).
fn sequences(app: &FilmcraftApp) -> Vec<(u64, String)> {
    let mut all: Vec<(u64, String)> = app.session.project.sequences().map(|i| (i.id.0, i.name.clone())).collect();
    all.sort_by_key(|(id, _)| *id);
    all
}

/// The headline: what is open and what is not.
fn headline(film: Option<&str>, has_sequence: bool) -> String {
    match (film, has_sequence) {
        (Some(film), true) => tlf!("{film} is open. its timeline is closed.", film = film),
        (None, true) => tl!("the film is open. its timeline is closed.").to_string(),
        (_, false) => tl!("no timeline yet. drop footage here and it starts one.").to_string(),
    }
}

/// Hook, `panels::timeline::empty::show`: draws Tokigami's empty timeline instead of stock's
/// (no demo button). False with the skin off, and stock draws its own.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    let film = film(app);
    let sequences = sequences(app);
    // the fold-time look trial: a folded strip or a crease above the notice
    let room = ui.available_rect_before_wrap();
    if room.height() > 150.0 {
        let painter = ui.painter_at(room);
        crate::hyprcut_fold_look::empty_art(&painter, egui::pos2(room.center().x, room.min.y + room.height() * 0.3), (room.width() * 0.22).clamp(120.0, 240.0));
    }
    // the buttons' closures run when the notice shows, after the loop: a cell they can all share
    let open = std::cell::Cell::new(None);
    {
        let mut notice = crate::panels::empty_state(headline(film.as_deref(), !sequences.is_empty()));
        for (id, name) in sequences.iter().take(MOST) {
            let button = Button::new(tlf!("open {sequence}", sequence = name)).variant(Variant::PRIMARY).automation_key(format!("timeline.openSequence.{id}"));
            notice = notice.content(button, |out| {
                if out.clicks > 0 {
                    open.set(Some(*id));
                }
            });
        }
        let hint = if sequences.len() > MOST {
            tl!("or double-click a sequence in the project panel.").to_string()
        } else if sequences.is_empty() {
            tl!("or drag clips here from the project panel.").to_string()
        } else {
            tl!("or drop footage here for a new one.").to_string()
        };
        notice = notice.content(Text::new(hint).shade(Shade::Muted), |_| {});
        notice.show(ui);
    }
    if let Some(id) = open.get()
        && let Err(e) = crate::menus::invoke(app, ui.ctx(), "sequence.open", json!({ "item": id }))
    {
        app.ui.status = e;
    }
    true
}

/// Hook, the Timeline group's title while no sequence is open: stock's "(no sequences)" is wrong
/// when the film has some. `None` with the skin off.
pub(crate) fn title(app: &FilmcraftApp) -> Option<String> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    Some(if app.session.project.sequences().next().is_some() { tl!("Timeline: closed").to_string() } else { tl!("Timeline: empty").to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headline_never_says_nothing_exists_when_the_film_has_a_sequence() {
        let closed = headline(Some("full-cabin-draft2"), true);
        assert!(closed.contains("full-cabin-draft2") && closed.contains("closed"));
        assert!(headline(None, true).contains("closed"));
        assert!(!headline(Some("x"), false).contains("closed"), "no sequence: nothing was closed");
    }
}
