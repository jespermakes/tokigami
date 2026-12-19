//! Our panels' automation ids in the access tree (Jesper Makes fork, 16 Dec 2026).
//!
//! Before upstream's December port, `ui.elements` and `ui.click {id}` read the app's automation
//! registry (`automation::Registry`, `app.auto`), and our panels register their parts there. Now
//! they read the access tree, where a part's id is its AccessKit `author_id` (craft widgets set it
//! from `automation_key`). So each id our panels register is also put in the access tree:
//!
//! - a widget (`Registry::add_response`): its own node gets the id, if it has none, and the
//!   click action when it takes clicks (`ui.click` presses only a node that declares it);
//! - a painted part with no widget (`Registry::add`): a node of its own over its rect, as
//!   upstream's `automation::access_region` makes one, that `ui.click` may press.
//!
//! `ui.click {id}` sends a region's node an AccessKit click, which no widget of ours answers to:
//! [`frame`] passes it on to the widget under the region's middle.
//!
//! The registry itself is also started afresh each frame again ([`frame`]); upstream stopped
//! calling `begin_frame` when it stopped reading the registry, and it grew every frame.
//!
//! Hooks: `automation.rs` (two lines), `hyprcut_brand::tick` ([`frame`]). Nothing with the skin off.

use std::cell::{Cell, RefCell};

use egui::Rect;

thread_local! {
    /// The window being drawn, for the nodes [`region`] makes (the registry has no context).
    static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    /// The nodes [`region`] made this frame, with their rects: a click on one is passed on.
    static REGIONS: RefCell<Vec<(egui::accesskit::NodeId, Rect)>> = const { RefCell::new(Vec::new()) };
    /// The part of the window a scrolled page shows ([`in_view`]): a region names only what of it is in there.
    static VIEW: Cell<Option<Rect>> = const { Cell::new(None) };
}

/// Runs `draw` with the regions it makes cut to `view`, as a list does in a scrolled page: a
/// part half in view names that half, a part out of view no node at all.
pub fn in_view<R>(view: Rect, draw: impl FnOnce() -> R) -> R {
    let outer = VIEW.with(|v| v.replace(Some(view)));
    let out = draw();
    VIEW.with(|v| v.set(outer));
    out
}

/// Start of each frame: the registry starts empty, and [`region`] knows the window.
pub fn frame(app: &mut crate::FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() || ctx.current_pass_index() != 0 {
        return;
    }
    app.auto.begin_frame();
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    let last = REGIONS.with(|r| std::mem::take(&mut *r.borrow_mut()));
    pass_clicks_on(ctx, &last);
}

/// A click `ui.click {id}` sent to one of last frame's region nodes goes to the clickable widget
/// under the region's middle (the smallest), which is what a click there with the pointer presses.
fn pass_clicks_on(ctx: &egui::Context, regions: &[(egui::accesskit::NodeId, Rect)]) {
    use egui::accesskit::Action;
    let aimed = |target| regions.iter().find(|(node, _)| *node == target).map(|(_, rect)| *rect);
    let asked: Vec<Rect> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::AccessKitActionRequest(r) if r.action == Action::Click => aimed(r.target_node),
                _ => None,
            })
            .collect()
    });
    if asked.is_empty() {
        return;
    }
    let widgets: Vec<(egui::Id, Rect)> = ctx.viewport(|v| {
        v.prev_pass.widgets.layers().flat_map(|(_, ws)| ws.iter()).filter(|w| w.enabled && w.sense.senses_click()).map(|w| (w.id, w.rect)).collect()
    });
    let under = |rect: Rect| {
        widgets.iter().filter(|(_, r)| r.contains(rect.center())).min_by(|a, b| a.1.area().total_cmp(&b.1.area())).map(|(id, _)| id.accesskit_id())
    };
    ctx.input_mut(|i| {
        for e in &mut i.events {
            if let egui::Event::AccessKitActionRequest(r) = e
                && r.action == Action::Click
                && let Some(widget) = aimed(r.target_node).and_then(under)
            {
                r.target_node = widget;
            }
        }
    });
}

/// Hook, `Registry::add_response`: the widget's node carries `id`, unless it has a key already.
pub fn widget(response: &egui::Response, id: &str) {
    if !crate::hyprcut::enabled() || !response.ctx.has_accesskit_node(response.id) {
        return;
    }
    let clicks = response.sense.senses_click() && response.enabled();
    let view = VIEW.with(Cell::get);
    response.ctx.accesskit_node_builder(response.id, |node| {
        if node.author_id().is_none() {
            node.set_author_id(id.to_owned());
        }
        // in a scrolled page ([`in_view`]): the part in view, or no node for a widget out of view
        if let Some(view) = view {
            let part = response.rect.intersect(view);
            if part.is_positive() {
                node.set_bounds(egui::accesskit::Rect {
                    x0: f64::from(part.min.x),
                    y0: f64::from(part.min.y),
                    x1: f64::from(part.max.x),
                    y1: f64::from(part.max.y),
                });
            } else {
                node.set_hidden();
            }
        }
        // `ui.click {id}` presses only a node that declares the click
        if clicks {
            node.add_action(egui::accesskit::Action::Click);
        }
    });
}

/// Hook, `Registry::add`: a node of its own for a part with no widget, so `ui.elements` lists it
/// and `ui.click {id}` presses its middle.
pub fn region(viewport: egui::ViewportId, id: &str, rect: Rect, label: &str) {
    let rect = VIEW.with(Cell::get).map_or(rect, |view| rect.intersect(view));
    if !crate::hyprcut::enabled() || !rect.is_positive() {
        return;
    }
    CTX.with(|c| {
        let Some(ctx) = c.borrow().clone() else { return };
        if ctx.viewport_id() != viewport {
            return;
        }
        let node_id = egui::Id::unique(("hyprcut-access-region", id));
        REGIONS.with(|r| r.borrow_mut().push((node_id.accesskit_id(), rect)));
        ctx.accesskit_node_builder(node_id, |node| {
            node.set_role(egui::accesskit::Role::GenericContainer);
            node.set_author_id(id.to_owned());
            node.set_label(label.to_owned());
            // the registry let `ui.click {id}` press any part it listed, at its middle
            node.add_action(egui::accesskit::Action::Click);
            node.set_bounds(egui::accesskit::Rect {
                x0: f64::from(rect.min.x),
                y0: f64::from(rect.min.y),
                x1: f64::from(rect.max.x),
                y1: f64::from(rect.max.y),
            });
        });
    });
}

/// Where the access tree last put the node keyed `key` in the window being drawn: a part another
/// component lays out and reports only there (the timeline's ruler). `None` before it was drawn.
pub fn bounds(key: &str) -> Option<Rect> {
    CTX.with(|c| {
        let ctx = c.borrow().clone()?;
        let tree = craft::ui::runtime::windows::WindowHost::of(&ctx).access_tree_view(ctx.viewport_id())?;
        tree.find_key(key).into_iter().find_map(|node| tree.bounds_of(node))
    })
}
