//! Hyprcut: kind tabs and a clickable trail in the media panel (Jesper Makes fork).
//!
//! The tabs (All, Footage, Sound effects, Music, Voice-over, Graphics) are views of the one film:
//! each shows the bin of that name at the top of the film, the bins Sort and the kits fill
//! (`filmcraft_engine::hyprcut_bins`). Nothing is kept twice and nothing is stored: the tab that
//! is lit follows from the bin the panel shows. A kind with no bin yet is drawn faint and says so.
//!
//! Since the 16 Dec merge the panel is the framework's media bin, with its own breadcrumb: our
//! trail of buttons is gone. One hook in `panels/project.rs`: [`above_bin`], the tabs and the kit
//! row over the bin, which then takes the rest of the panel.

use egui::{Rect, Sense, Stroke, pos2, vec2};
use filmcraft_engine::hyprcut_bins::Role;
use filmcraft_project::{Bin, BinEntry, BinId};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;
use crate::panels::project::{Panel, navigate, shown_bin_of};

const TAB_H: f32 = 24.0;

/// The kinds that get a tab, in the order they show. Sound that says nothing about itself (the
/// bin `Sound`) has none: it is under All.
const KINDS: [Role; 5] = [Role::Footage, Role::SoundEffects, Role::Music, Role::VoiceOver, Role::Graphics];

fn full_name(role: Role) -> String {
    match role {
        Role::Footage => tl!("Footage"),
        Role::SoundEffects => tl!("Sound effects"),
        Role::Music => tl!("Music"),
        Role::VoiceOver => tl!("Voice-over"),
        Role::Graphics => tl!("Graphics"),
        Role::Sound => tl!("Sound"),
    }
    .to_string()
}

/// The name a tab falls back to when the panel is too narrow for the full ones.
fn short_name(role: Role) -> String {
    match role {
        Role::SoundEffects => tl!("SFX").to_string(),
        Role::VoiceOver => tl!("VO").to_string(),
        other => full_name(other),
    }
}

/// The bin of a kind: the one of its name at the top of the film.
pub fn kind_bin(root: &Bin, role: Role) -> Option<BinId> {
    root.children.iter().find_map(|c| match c {
        BinEntry::Bin(b) if b.name.eq_ignore_ascii_case(role.bin()) => Some(b.id),
        _ => None,
    })
}

/// The bins from the top of the film down to `target`, each with its name (empty at the top).
pub fn path_to(root: &Bin, target: BinId) -> Vec<(BinId, String)> {
    fn walk(b: &Bin, target: BinId, path: &mut Vec<(BinId, String)>) -> bool {
        for c in &b.children {
            if let BinEntry::Bin(sub) = c {
                path.push((sub.id, sub.name.clone()));
                if sub.id == target || walk(sub, target, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }
    let mut path = Vec::new();
    if root.id != target {
        walk(root, target, &mut path);
    }
    path
}

/// The kind whose bin holds the bin shown (None: the top of the film, or a bin of no kind).
pub fn shown_kind(root: &Bin, shown: BinId) -> Option<Role> {
    let top = path_to(root, shown).first().map(|(id, _)| *id)?;
    KINDS.into_iter().find(|k| kind_bin(root, *k) == Some(top))
}

/// The kind tabs and the kit row at the top of the media panel's `ui`, taking their height there.
/// Only the panel itself has the tabs, not a bin opened in a tab or window of its own.
pub fn above_bin(app: &mut FilmcraftApp, ui: &mut egui::Ui, main: bool, pre: &str) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let rect = ui.available_rect_before_wrap();
    let rest = if main { tabs(app, ui, rect) } else { rect };
    let end = crate::hyprcut_kits::row(app, ui, rest, rest.min.y + 2.0, pre);
    let end = if main { crate::hyprcut_notes_row::row(app, ui, rest, end) } else { end }; // AF-5: the Story row
    ui.allocate_rect(Rect::from_min_max(rect.min, pos2(rect.max.x, end)), Sense::hover());
}

/// Draw the kind tabs at the top of the media panel's `rect`; gives back the rest of it.
fn tabs(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) -> Rect {
    let t = crate::hyprcut::tokens();
    let strip = Rect::from_min_size(rect.min + vec2(8.0, 2.0), vec2(rect.width() - 16.0, TAB_H));
    let root = &app.session.project.root;
    let lit = shown_kind(root, shown_bin_of(app, Panel::Main));
    // (kind, its bin, lit); None is All
    let mut entries: Vec<(Option<Role>, Option<BinId>, bool)> = vec![(None, Some(root.id), lit.is_none())];
    entries.extend(KINDS.into_iter().map(|k| (Some(k), kind_bin(root, k), lit == Some(k))));
    let font = Tokens::ui(crate::panels::project::font(app));
    let (pad, gap) = (9.0, 2.0);
    let name = |k: Option<Role>, short: bool| match k {
        None => tl!("All").to_string(),
        Some(k) if short => short_name(k),
        Some(k) => full_name(k),
    };
    let width = |short: bool| -> f32 {
        entries.iter().map(|(k, ..)| ui.painter().layout_no_wrap(name(*k, short), font.clone(), t.text).size().x + 2.0 * pad + gap).sum()
    };
    let short = width(false) > strip.width();
    // a panel too narrow for the short names too gets a second row of them (no tab under the next panel)
    let widths: Vec<f32> = entries.iter().map(|(k, ..)| ui.painter().layout_no_wrap(name(*k, short), font.clone(), t.text).size().x + 2.0 * pad).collect();
    let places = crate::hyprcut_kits::pack(&widths, strip.width(), strip.width(), gap);
    let rows = places.last().map_or(1, |(row, _)| row + 1);
    let strip = Rect::from_min_size(strip.min, vec2(strip.width(), TAB_H * rows as f32));
    let painter = ui.painter().with_clip_rect(strip.intersect(ui.clip_rect()));
    let mut go: Option<(Option<Role>, Option<BinId>)> = None;
    for ((kind, bin, is_lit), (row, x)) in entries.into_iter().zip(places) {
        let label = name(kind, short);
        let there = bin.is_some();
        let color = if is_lit {
            t.tab_text_active
        } else if there {
            t.tab_text
        } else {
            t.text_faint
        };
        let g = painter.layout_no_wrap(label, font.clone(), color);
        let r = Rect::from_min_size(pos2(strip.min.x + x, strip.min.y + TAB_H * row as f32), vec2(g.size().x + 2.0 * pad, TAB_H - 2.0));
        let id = format!("project.kind.{}", kind.map_or("all", Role::bin));
        let tip = match kind {
            None => tl!("Everything in the film").to_string(),
            Some(k) if there => tlf!("The film's {kind}", kind = full_name(k).to_lowercase()),
            Some(k) => tlf!("No {kind} bin in this film yet: Sort makes it from the loose media", kind = full_name(k)),
        };
        let resp = ui.interact(r, egui::Id::unique(&id), Sense::click()).on_hover_text(tip);
        // the whole name for a screen reader and the control door, also when the tab shows it short
        let said = name(kind, false);
        app.auto.add(&id, r, &if is_lit { tlf!("{said}, shown", said) } else { said });
        if is_lit || resp.hovered() || resp.has_focus() {
            painter.rect_filled(r, 3.0, if is_lit { t.pressed } else { t.hover });
        }
        if is_lit {
            // not by colour alone: the lit tab also carries a line
            painter.line_segment([pos2(r.min.x + pad, r.max.y - 1.0), pos2(r.max.x - pad, r.max.y - 1.0)], Stroke::new(2.0, t.accent));
        }
        painter.galley(pos2(r.min.x + pad, r.center().y - g.size().y / 2.0), g, color);
        if resp.clicked() {
            go = Some((kind, bin));
        }
    }
    match go {
        Some((_, Some(bin))) => navigate(app, Panel::Main, Some(bin.0)),
        Some((Some(k), None)) => app.ui.status = tlf!("No {kind} bin in this film yet: Sort makes it from the loose media", kind = full_name(k)),
        _ => {}
    }
    Rect::from_min_max(pos2(rect.min.x, strip.max.y), rect.max)
}

/// Bring Online in a media item's right-click menu, only on an offline file: links it to the
/// file at its own saved path again (`hyprcut.media.bringOnline`), refusing a different file
/// there. Hook in `panels/project_views.rs` `item_nodes`, above Link Media.
pub fn bring_online(app: &FilmcraftApp, id: filmcraft_project::ItemId) -> Option<craft::menu::Node> {
    if !crate::hyprcut::enabled() || !filmcraft_engine::hyprcut_online::can_bring_online(&app.session, id) {
        return None;
    }
    let run = craft::keymap::CommandRef::with_params("hyprcut.media.bringOnline", serde_json::json!({"items": [id.0]}));
    Some(craft::menu::Node::from(craft::menu::Item::new(run, tl!("Bring Online").to_string()).key("project.itemMenu.bringOnline".to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::Project;

    /// A film with Sound effects / clicks / small, and a bin of no kind.
    fn film() -> (Project, BinId, BinId, BinId, BinId) {
        let mut pr = Project::default();
        let sfx = pr.add_bin("Sound effects", None);
        let clicks = pr.add_bin("clicks", Some(sfx));
        let small = pr.add_bin("small", Some(clicks));
        let other = pr.add_bin("Day 3", None);
        (pr, sfx, clicks, small, other)
    }

    #[test]
    fn each_level_of_the_trail_is_the_bin_a_click_on_it_shows() {
        let (pr, sfx, clicks, small, _) = film();
        let ids: Vec<BinId> = path_to(&pr.root, small).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec![sfx, clicks, small]);
        assert!(path_to(&pr.root, pr.root.id).is_empty(), "the top of the film has no levels below the film's name");
    }

    #[test]
    fn a_bin_deep_inside_a_kind_keeps_that_kinds_tab_lit() {
        let (pr, _, _, small, other) = film();
        assert_eq!(shown_kind(&pr.root, small), Some(Role::SoundEffects));
        assert_eq!(shown_kind(&pr.root, other), None, "a bin of his own is under All");
        assert_eq!(shown_kind(&pr.root, pr.root.id), None);
        assert_eq!(kind_bin(&pr.root, Role::Music), None, "a kind with no bin has nowhere to go");
    }
}
