//! Tokigami: links to tokigami.org (Jesper Makes fork, SITE-1, 17 Dec 2026).
//!
//! The pages and their addresses are one table in the engine (`filmcraft_engine::hyprcut_site`).
//! This file opens them: the command `hyprcut.site.open {"page": ...}` and the Help menu rows run
//! through [`command`], which hands the address to the app's one link route (`links::open`: the
//! default browser through `xdg-open`, `open` or the Windows handler, started without waiting).
//! The small "learn more" links at the spots that need one ([`link`] in a laid-out panel,
//! [`painted`] on the hand-drawn pages) only run that command, so an agent can do what they do.
//!
//! The spots, each to the one page that answers its question: the Start page's making steps
//! (start), each step's tile (record, vocut, roughcut, manual for Edit, agents), the Record page's
//! intro card (record), the agent panel's install card (agents) and the About card (home).
//!
//! `HYPRCUT_NO_BROWSER=1` (the hidden lab sets it) opens nothing and says so: a run there must
//! never start a browser.

use egui::{Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::hyprcut_site::{self as site, HELP, OPEN};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// Every command this file answers.
fn ours(id: &str) -> bool {
    id == OPEN || HELP.iter().any(|(c, _, _)| *c == id)
}

/// With the skin off the site's commands are not in the menus: stock has its own Help links.
pub fn hidden(id: &str) -> bool {
    !crate::hyprcut::enabled() && ours(id)
}

/// The Help menu row's hint: the address it opens, as stock's link rows show theirs.
pub fn menu_hint(id: &str) -> Option<String> {
    let (_, _, key) = HELP.iter().find(|(c, _, _)| *c == id)?;
    crate::hyprcut::enabled().then(|| site::url(key)).flatten()
}

/// Whether a browser may be started. The lab sets `HYPRCUT_NO_BROWSER=1`.
fn browser_allowed() -> bool {
    std::env::var_os("HYPRCUT_NO_BROWSER").is_none_or(|v| v.is_empty() || v == "0")
}

/// `menus::route` hook: opens the page a site command names.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() || !ours(id) {
        return None;
    }
    let page = match site::asked(id, params) {
        Ok(p) => p,
        Err(e) => return Some(Err(e)),
    };
    let url = site::url(page.key).unwrap_or_default();
    Some(Ok(open(app, ctx, page.key, &url, browser_allowed())))
}

/// Hands `url` to the link route, or with `allowed` false opens nothing and says so.
fn open(app: &mut FilmcraftApp, ctx: &egui::Context, key: &str, url: &str, allowed: bool) -> Value {
    if !allowed {
        app.status(tlf!("Not opened here (no browser in this session): {url}", url = url));
        return json!({"page": key, "url": url, "opened": false, "note": "HYPRCUT_NO_BROWSER is set: nothing was opened"});
    }
    crate::links::open(app, ctx, url);
    // the same words as the link route's, so a browser that fails takes them back (links::route_failures)
    app.status(tlf!("Opened {url}", url = url));
    json!({"page": key, "url": url, "opened": true, "note": "a browser that cannot start shows the address to copy"})
}

/// What a link says to a screen reader: the visible words first, then the page it opens.
fn name(shown: &str, key: &str) -> String {
    let title = site::page(key).map(|p| crate::i18n::t(p.title)).unwrap_or_default();
    if title.is_empty() || shown == title { shown.to_string() } else { format!("{shown}: {title}") }
}

fn run(app: &mut FilmcraftApp, ctx: &egui::Context, key: &str) {
    if let Err(e) = crate::menus::invoke(app, ctx, OPEN, json!({"page": key})) {
        app.status(e);
    }
}

/// A small link in a laid-out panel: `shown ↗`, a link to the screen reader, Tab reaches it,
/// Enter or a click opens the page. Automation id `site.<key>`.
pub fn link(app: &mut FilmcraftApp, ui: &mut egui::Ui, key: &str, shown: &str) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let pal = crate::hyprcut::palette();
    let text = format!("{shown} ↗");
    let galley = ui.painter().layout_no_wrap(text, Tokens::ui(12.0), pal.soft);
    let (r, resp) = ui.allocate_exact_size(galley.size() + vec2(8.0, 6.0), Sense::click());
    draw(app, &ui.painter().clone(), r, resp, galley, (key, shown));
}

/// A small link drawn on a hand-painted page, its right edge at `right_top`. `chip`: a framed
/// "?" (on the Start page's tiles) instead of the words. Returns the rect it took.
pub fn painted(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, right_top: egui::Pos2, key: &str, shown: &str, chip: bool) -> Rect {
    if !crate::hyprcut::enabled() {
        return Rect::from_min_size(right_top, egui::Vec2::ZERO);
    }
    let pal = crate::hyprcut::palette();
    let text = if chip { shown.to_string() } else { format!("{shown} ↗") };
    let galley = p.layout_no_wrap(text, Tokens::ui(if chip { 10.5 } else { 12.0 }), pal.soft);
    let size = if chip { vec2(14.0, 14.0) } else { galley.size() + vec2(8.0, 6.0) };
    let r = Rect::from_min_size(pos2(right_top.x - size.x, right_top.y), size);
    let resp = ui.interact(r, egui::Id::unique(("hc-site", key, r.min.x as i32, r.min.y as i32)), Sense::click());
    if chip {
        p.rect_filled(r, 0.0, pal.tile);
        p.rect_stroke(r, 0.0, Stroke::new(1.0, if resp.hovered() || resp.has_focus() { pal.accent } else { pal.raise }), StrokeKind::Inside);
    } else {
        p.rect_filled(r, 0.0, pal.desk); // over a rule the link sits on
    }
    draw(app, p, r, resp, galley, (key, shown));
    r
}

/// Paints a link's words in `r` and opens its page on a click, Enter or Space. `what`: the page key
/// and the visible words.
fn draw(app: &mut FilmcraftApp, p: &egui::Painter, r: Rect, resp: egui::Response, galley: std::sync::Arc<egui::Galley>, what: (&str, &str)) {
    let (key, shown) = what;
    let pal = crate::hyprcut::palette();
    let lit = resp.hovered() || resp.has_focus();
    let label = name(shown, key);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &label));
    app.auto.add_response(&format!("site.{key}"), &resp, &label);
    let at = r.center() - galley.size() / 2.0;
    p.galley_with_override_text_color(at, galley.clone(), if lit { pal.accent } else { pal.soft });
    if lit && galley.size().x > 14.0 {
        // underlined while it has the pointer or the keyboard, so colour is not the only sign
        let y = at.y + galley.size().y;
        p.line_segment([pos2(at.x, y), pos2(at.x + galley.size().x, y)], Stroke::new(1.0, pal.accent));
    }
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), 0.0, Stroke::new(1.0, pal.text), StrokeKind::Outside);
    }
    if resp.clicked() {
        run(app, &resp.ctx.clone(), key);
    }
}

// ------------------------------------------------------------------ the hooks at each spot

/// Start page hook, the fold row: "how it works" just left of the row's key, to the Start page's
/// manual page (what the making steps are and how they go together).
pub fn start_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, key_left: f32, mid: f32) {
    painted(app, ui, p, pos2(key_left - 10.0, mid - 10.0), "start", tl!("how it works"), false);
}

/// Start page hook, one making step's tile: "learn more" with its left edge at `left_top`, to the
/// page for that step (`hyprcut_step_look` places it under the step's promise). `step` is the
/// tile's key (record, vocut, roughcut, edit, agent). Returns the rect it took.
pub fn tile_link(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, step: &str, left_top: egui::Pos2) -> Option<Rect> {
    let key = tile_page(step)?;
    if !crate::hyprcut::enabled() {
        return None;
    }
    let pal = crate::hyprcut::palette();
    let galley = p.layout_no_wrap(format!("{} ↗", tl!("learn more")), Tokens::ui(12.0), pal.soft);
    let r = Rect::from_min_size(left_top, galley.size() + vec2(0.0, 4.0));
    let resp = ui.interact(r.expand(3.0), egui::Id::unique(("hc-site-tile", step)), Sense::click());
    // the words sit on the tile itself: no ground of their own, as `painted` gives a link over a rule
    let at = r.min;
    draw(app, p, Rect::from_min_size(at, galley.size()), resp, galley, (key, tl!("learn more")));
    Some(r)
}

/// The page that answers "how does this step work?".
fn tile_page(step: &str) -> Option<&'static str> {
    Some(match step {
        "record" => "record",
        "vocut" => "vocut",
        "roughcut" => "roughcut",
        "edit" => "manual",
        "agent" => "agents",
        _ => return None,
    })
}

/// Record page hook, the intro card: "how it works" in its top right, to the recording page.
pub fn record_card(app: &mut FilmcraftApp, ui: &mut egui::Ui, right: f32, top: f32) {
    let p = ui.painter().clone();
    painted(app, ui, &p, pos2(right, top), "record", tl!("how it works"), false);
}

/// Agent panel hook, the install card's buttons: the page on cutting with your own agent.
pub fn agent_card(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    link(app, ui, "agents", tl!("how agents work in Tokigami"));
}

/// About card hook: the website, centred near the card's foot.
pub fn about(app: &mut FilmcraftApp, ui: &mut egui::Ui, card: Rect) {
    let p = ui.painter().clone();
    let w = p.layout_no_wrap("tokigami.org ↗".into(), Tokens::ui(12.0), egui::Color32::WHITE).size().x + 8.0;
    painted(app, ui, &p, pos2(card.center().x + w / 2.0, card.max.y - 40.0), "home", "tokigami.org", false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_tile_links_to_a_page_on_the_list() {
        for step in ["record", "vocut", "roughcut", "edit", "agent"] {
            let key = tile_page(step).unwrap_or_else(|| panic!("{step} has a page"));
            assert!(site::page(key).is_some(), "{step} links to {key}, which the site table must have");
        }
        assert!(tile_page("nope").is_none());
    }

    #[test]
    fn a_link_reads_its_visible_words_first() {
        let n = name("how it works", "record");
        assert!(n.starts_with("how it works") && n.len() > "how it works".len(), "{n}");
    }
}
