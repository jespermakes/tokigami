//! Tokigami's people (Jesper Makes fork, 19 Dec 2026): who started it and who makes it with him.
//!
//! One list for the app and the website: the `[tokigami.<login>]` tables of
//! `contributors/people.toml`, compiled in here (the site reads the same tables in
//! `site/scripts/people.mjs`). About lists them ([`lines`]); the Start page's credit carries a
//! quiet "who makes it" link to the site's /people page ([`credit_links`]) next to "tokigami.org",
//! in place of a name.
//!
//! Consent first (AGENTS.md rule 20): a person whose `consent_source` is empty is left out. The
//! hidden lab can show them with `HYPRCUT_SHOW_PENDING=1`, marked "waiting for consent", so a
//! screenshot shows what the list will be once they say yes.

use std::sync::LazyLock;

use egui::{Align2, Rect, Sense, Stroke, StrokeKind, pos2};
use serde_json::json;

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// The list, as the repository holds it.
const SOURCE: &str = include_str!("../../../contributors/people.toml");

/// One person of Tokigami, as they chose to be named. Their `links.*` are for the website; About
/// names them only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub login: String,
    pub name: String,
    /// The site's words after the name ("who started it").
    pub role: String,
    /// About's sentence after the name ("started it": "Jesper Makes started it.").
    pub about: String,
    /// They said yes to being listed (`consent_source` is filled in).
    pub consented: bool,
}

/// The `[tokigami.<login>]` tables of `text`, in file order. Plain one-line `key = "value"`
/// strings only, as the file's comment asks; a table without a name is skipped.
pub fn parse(text: &str) -> Vec<Person> {
    let mut out: Vec<Person> = Vec::new();
    let mut open = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            open = match head.strip_prefix("tokigami.") {
                Some(login) if !login.is_empty() => {
                    out.push(Person { login: login.to_string(), name: String::new(), role: String::new(), about: String::new(), consented: false });
                    true
                }
                _ => false,
            };
            continue;
        }
        let (Some(person), true) = (out.last_mut(), open) else { continue };
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let Some(value) = value.strip_prefix('"').and_then(|v| v.split_once('"')).map(|(v, _)| v.trim()) else { continue };
        match key.trim() {
            "name" => person.name = value.to_string(),
            "role" => person.role = value.to_string(),
            "about" => person.about = value.to_string(),
            "consent_source" => person.consented = !value.is_empty(),
            _ => {}
        }
    }
    out.retain(|p| !p.name.is_empty());
    out
}

static ALL: LazyLock<Vec<Person>> = LazyLock::new(|| parse(SOURCE));

/// Whether the lab asked to see people who have not said yes yet.
fn show_pending() -> bool {
    std::env::var_os("HYPRCUT_SHOW_PENDING").is_some_and(|v| v == "1")
}

/// The people the app names: those who said yes (and in the lab, with `HYPRCUT_SHOW_PENDING=1`,
/// those still waiting).
pub fn shown() -> Vec<&'static Person> {
    let pending = show_pending();
    ALL.iter().filter(|p| p.consented || pending).collect()
}

/// One person as About says it: "Jesper Makes started it.", and a mark while they have not said yes.
pub fn line(p: &Person) -> String {
    let mut s = p.name.clone();
    if !p.about.is_empty() {
        s.push(' ');
        s.push_str(crate::i18n::t(&p.about));
    }
    s.push('.');
    if !p.consented {
        s.push_str("  ");
        s.push_str(tl!("(waiting for consent)"));
    }
    s
}

/// About's lines, one per person shown.
pub fn lines() -> Vec<String> {
    shown().into_iter().map(line).collect()
}

/// The people in one line, for the framework's About text: About's sentences, one after another.
pub fn one_line() -> String {
    shown().into_iter().map(line).collect::<Vec<_>>().join(" ")
}

/// The Start page's credit, after the licence: "tokigami.org ↗" (the website) and "who makes it ↗"
/// (the site's /people page), each a link that Tab reaches and Enter or a click runs. Both only run
/// the registered command `hyprcut.site.open`, so an agent can do what they do.
/// `left_mid`: where the first link starts, on the line's middle.
pub fn credit_links(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, left_mid: egui::Pos2) {
    let open = |page: &str| (filmcraft_engine::hyprcut_site::OPEN, json!({"page": page}));
    let site = small_link(app, ui, p, left_mid, ("tokigami.org ↗", "tokigami.org"), "home.credit.site", open("home"));
    let who = tl!("who makes it");
    let shown = format!("{who} ↗");
    small_link(app, ui, p, pos2(site.max.x + 10.0, left_mid.y), (&shown, who), "home.credit.people", open("people"));
}

/// A small painted link at `left_mid` that runs `command` when clicked; returns the rect it took.
/// `words`: what it shows and what a screen reader says. `id`: its automation id.
fn small_link(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    p: &egui::Painter,
    left_mid: egui::Pos2,
    words: (&str, &str),
    id: &str,
    command: (&str, serde_json::Value),
) -> Rect {
    let (shown, name) = words;
    let pal = crate::hyprcut::palette();
    let galley = p.layout_no_wrap(shown.to_string(), Tokens::ui(11.0), pal.soft);
    let r = Rect::from_min_size(pos2(left_mid.x, left_mid.y - galley.size().y / 2.0), galley.size());
    let resp = ui.interact(r.expand(3.0), egui::Id::unique(("hc-credit-link", id)), Sense::click());
    let lit = resp.hovered() || resp.has_focus();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
    app.auto.add_response(id, &resp, name);
    p.galley_with_override_text_color(r.min, galley, if lit { pal.accent } else { pal.soft });
    if lit {
        // underlined while it has the pointer or the keyboard, so colour is not the only sign
        p.line_segment([pos2(r.min.x, r.max.y), pos2(r.max.x, r.max.y)], Stroke::new(1.0, pal.accent));
    }
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), 0.0, Stroke::new(1.0, pal.text), StrokeKind::Outside);
    }
    if resp.clicked() {
        let (id, params) = command;
        if let Err(e) = crate::menus::invoke(app, &resp.ctx.clone(), id, params) {
            app.status(e);
        }
    }
    r
}

/// About card: the people, one centred line each from `top`, `step` apart. Returns where they end.
pub fn about_lines(painter: &egui::Painter, cx: f32, top: f32, step: f32, font: egui::FontId) -> f32 {
    let pal = crate::hyprcut::palette();
    let mut y = top;
    for (i, l) in lines().into_iter().enumerate() {
        let color = if i == 0 { pal.text } else { pal.text.gamma_multiply(0.92) };
        painter.text(pos2(cx, y), Align2::CENTER_CENTER, l, font.clone(), color);
        y += step;
    }
    y - step
}

/// The extra height About needs for people past the first.
pub fn about_extra(step: f32) -> f32 {
    shown().len().saturating_sub(1) as f32 * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_people_come_from_the_tokigami_tables_in_file_order() {
        let all = parse(SOURCE);
        assert!(all.len() >= 2, "{all:?}");
        assert_eq!(all[0].name, "Jesper Makes", "who started it is listed first");
        assert!(all.iter().all(|p| !p.login.is_empty()));
        // FilmCraft's own [people.*] contributors are not Tokigami's people
        assert!(all.iter().all(|p| p.name != "Benji Stinson"));
    }

    #[test]
    fn hyprcut_people_without_consent_are_marked_and_left_out_by_default() {
        let text = "[people.x]\nreal_name = \"X\"\n[tokigami.a]\nname = \"A\"\nabout = \"started it\"\nconsent_source = \"A, today\"\n[tokigami.b]\nname = \"B\"\nconsent_source = \"\"\n";
        let all = parse(text);
        assert_eq!(all.iter().map(|p| (p.name.as_str(), p.consented)).collect::<Vec<_>>(), [("A", true), ("B", false)]);
        assert!(line(&all[1]).len() > "B.".len(), "a person waiting for consent carries a mark");
        assert!(line(&all[0]).starts_with('A') && line(&all[0]).contains("started it"));
    }
}
