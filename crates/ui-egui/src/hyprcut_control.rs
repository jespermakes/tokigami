//! Tokigami control methods (Jesper Makes fork): `ui.texts`.
//!
//! `ui.elements` names the controls of the access tree. Half of what a stranger reads is plain text
//! (the header title, the Settings explanations, the card promises), and some of it is painted with
//! no node at all (a step card's name). `ui.texts {prefix?}` answers with both, read at the end of
//! the next UI pass:
//!
//! - `nodes`: every node of the main window's access tree that has a name or a value and is not
//!   hidden, `{widgetId, id, role, name, value, rect, elided}`; `id` the automation key when the
//!   node has one. `elided` is true when a run painted inside the node's rect was cut with "…"
//!   from the node's own text.
//! - `painted`: every run of text painted in the pass and seen at least in part,
//!   `{text, full?, rect, clip, elided, clipped, node?}`: `text` what shows (the glyphs, with the
//!   "…" a cut ends in), `full` the text it was laid out from when that differs, `rect` the run's
//!   whole extent and `clip` the rect it is clipped to, `elided` egui's own flag for a galley it
//!   cut, `clipped` how far the run runs past its clip on each side `[left, top, right, bottom]`
//!   (points, 0 when inside), `node` the `widgetId` of the smallest named node that holds it.
//!
//! The request is held in the logic pass and answered once the UI pass has painted, before egui
//! takes the shapes (`after_pass`), so the shapes and the tree are those of one frame. With the
//! skin off the method is not ours and stock answers that it does not know it.

use std::cell::RefCell;
use std::sync::mpsc::Sender;

use craft::automation::ControlRequest;
use craft::automation::control::ControlResponse;
use craft::ui::runtime::windows::WindowHost;
use egui::{Rect, Shape, ViewportId};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The method name.
const TEXTS: &str = "ui.texts";
/// `hyprcut.osOpen {"paths": [...]}`: open files as the desktop would hand them over (the lab).
const OS_OPEN: &str = "hyprcut.osOpen";

/// Points a run may stand past its clip before it counts as clipped (rounding to pixels).
const SLACK: f32 = 1.0;

thread_local! {
    /// The held `ui.texts` requests: their prefix and where the answer goes.
    static WAITING: RefCell<Vec<(String, Sender<ControlResponse>)>> = const { RefCell::new(Vec::new()) };
}

/// Hook, `app/control.rs` `drain_control`: hold a `ui.texts` request for the end of this frame's
/// UI pass. False for every other request.
pub fn from_control(app: &mut FilmcraftApp, ctx: &egui::Context, req: &ControlRequest) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    if req.method == OS_OPEN {
        // the lab's stand-in for a file the desktop hands the window (SP-07 bench): queued as
        // `app/input.rs` queues one, and opened the same way on the next pass
        let paths: Vec<std::path::PathBuf> =
            req.params.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect();
        let answer = if paths.is_empty() { Err("need `paths`".to_owned()) } else { Ok(serde_json::json!({"queued": paths.len()})) };
        if answer.is_ok() {
            app.os_files.push_back(paths);
            ctx.request_repaint();
        }
        let _ = req.reply.send(craft::automation::control::result_reply(answer));
        return true;
    }
    if req.method != TEXTS {
        return false;
    }
    let prefix = req.params.get("prefix").and_then(Value::as_str).unwrap_or("").to_owned();
    WAITING.with(|w| w.borrow_mut().push((prefix, req.reply.clone())));
    app.raise_for_control(ctx);
    true
}

/// Hook, `app/control.rs` `control_after_pass` (a pass egui keeps): answer the held requests with
/// what this pass painted and the tree of the frame last presented.
pub fn after_pass(ctx: &egui::Context) {
    let waiting = WAITING.with(|w| std::mem::take(&mut *w.borrow_mut()));
    if waiting.is_empty() {
        return;
    }
    let painted = painted_runs(ctx);
    let tree = WindowHost::of(ctx).access_tree_view(ViewportId::ROOT);
    for (prefix, reply) in waiting {
        let answer = match &tree {
            Some(tree) => Ok(texts(tree, &painted, &prefix)),
            None => Err(craft::automation::access::NO_TREE.to_owned()),
        };
        let _ = reply.send(craft::automation::control::result_reply(answer));
    }
}

/// One run of text painted in the pass.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// What shows: the glyphs, rows joined by a line break.
    pub shown: String,
    /// The text the galley was laid out from.
    pub full: String,
    /// The run's whole extent, as laid out.
    pub rect: Rect,
    /// The rect it is clipped to.
    pub clip: Rect,
    /// egui cut the galley to its room.
    pub elided: bool,
}

impl Run {
    /// How far the run stands past its clip on each side: `[left, top, right, bottom]`.
    pub fn clipped(&self) -> [f32; 4] {
        let past = |v: f32| if v > SLACK { v } else { 0.0 };
        [
            past(self.clip.min.x - self.rect.min.x),
            past(self.clip.min.y - self.rect.min.y),
            past(self.rect.max.x - self.clip.max.x),
            past(self.rect.max.y - self.clip.max.y),
        ]
    }

    /// Whether the run shows cut off: egui's flag, or a shown text that ends in "…" where the
    /// text it came from does not.
    pub fn cut(&self) -> bool {
        self.elided || (self.shown.trim_end().ends_with('…') && !self.full.trim_end().ends_with('…'))
    }
}

/// Every run of text this pass has painted so far in the main window, back to front, that shows
/// at least in part (its rect meets its clip). Reads a copy of egui's paint lists, so the frame
/// paints as it would.
pub fn painted_runs(ctx: &egui::Context) -> Vec<Run> {
    let order: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let to_global = ctx.memory(|m| m.to_global.clone());
    let mut layers = ctx.graphics(Clone::clone);
    let mut runs = Vec::new();
    for clipped in layers.drain(&order, &to_global) {
        collect(&clipped.shape, clipped.clip_rect, &mut runs);
    }
    runs
}

fn collect(shape: &Shape, clip: Rect, out: &mut Vec<Run>) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect(shape, clip, out);
            }
        }
        Shape::Text(text) if text.angle == 0.0 => {
            let galley = &text.galley;
            let rect = galley.rect.translate(text.pos.to_vec2());
            let shown = galley.rows.iter().map(|row| row.glyphs.iter().map(|g| g.chr).collect::<String>()).collect::<Vec<_>>().join("\n");
            if shown.trim().is_empty() || !rect.intersects(clip) || rect.intersect(clip).area() <= 0.0 {
                return;
            }
            out.push(Run { shown, full: galley.job.text.clone(), rect, clip, elided: galley.elided });
        }
        _ => {}
    }
}

fn rect_json(r: Rect) -> Value {
    json!([r.min.x, r.min.y, r.width(), r.height()])
}

/// Whether the run shows `text` cut off: it ends in "…", is not `text` itself, and what shows
/// before the "…" starts `text`. A framework cut run holds only its cut text, so this, and not the
/// run alone, tells "Toki…" cut from "Tokigami" from a "Browse…" written that way.
fn cut_from(run: &Run, text: &str) -> bool {
    let shown = run.shown.trim_end();
    let kept = shown.trim_end_matches('…').trim_end();
    shown.ends_with('…') && shown != text.trim_end() && !kept.is_empty() && text.starts_with(kept) && text.len() > kept.len()
}

/// The answer of `ui.texts`: the named nodes, then the painted runs, each run with the smallest
/// named node whose rect holds its middle.
fn texts(tree: &craft::ui::runtime::egui::access::AccessTree, painted: &[Run], prefix: &str) -> Value {
    struct Node {
        raw: u64,
        key: Option<String>,
        role: String,
        name: Option<String>,
        value: Option<String>,
        rect: Rect,
    }
    let mut nodes = Vec::new();
    let mut pending: Vec<_> = tree.root_key().into_iter().collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(key) = pending.pop() {
        if !seen.insert(key.raw()) || tree.is_hidden(key) {
            continue;
        }
        pending.extend(tree.children_of(key).into_iter().rev());
        let name = tree.name_of(key).filter(|n| !n.trim().is_empty()).map(str::to_owned);
        let value = tree.value_of(key).filter(|v| !v.trim().is_empty()).map(str::to_owned);
        let Some(rect) = tree.bounds_of(key).filter(|r| r.width() > 0.0 && r.height() > 0.0) else { continue };
        if name.is_none() && value.is_none() {
            continue;
        }
        let role = tree.role_of(key).map(|r| format!("{r:?}")).unwrap_or_default();
        let role = role.trim_start_matches("Node(").trim_end_matches(')').to_owned();
        nodes.push(Node { raw: key.raw(), key: tree.key_of(key).map(str::to_owned), role, name, value, rect });
    }
    let holder = |run: &Run| {
        nodes.iter().filter(|n| n.rect.expand(SLACK).contains(run.rect.intersect(run.clip).center())).min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
    };
    let keep = |key: &Option<String>| prefix.is_empty() || key.as_deref().is_some_and(|k| k.starts_with(prefix));
    let node_rows: Vec<Value> = nodes
        .iter()
        .filter(|n| keep(&n.key))
        .map(|n| {
            let elided = painted.iter().any(|run| {
                n.rect.expand(SLACK).contains(run.rect.intersect(run.clip).center()) && [&n.name, &n.value].into_iter().flatten().any(|t| cut_from(run, t))
            });
            json!({"widgetId": n.raw.to_string(), "id": n.key, "role": n.role, "name": n.name, "value": n.value, "rect": rect_json(n.rect), "elided": elided})
        })
        .collect();
    let run_rows: Vec<Value> = painted
        .iter()
        .filter_map(|run| {
            let node = holder(run);
            let cut = run.cut() || node.is_some_and(|n| [&n.name, &n.value].into_iter().flatten().any(|t| cut_from(run, t)));
            if !prefix.is_empty() && !node.is_some_and(|n| keep(&n.key)) {
                return None;
            }
            let mut row = json!({"text": run.shown, "rect": rect_json(run.rect), "clip": rect_json(run.clip), "elided": cut, "clipped": run.clipped(), "node": node.map(|n| n.raw.to_string())});
            if run.full != run.shown {
                row["full"] = json!(run.full);
            }
            Some(row)
        })
        .collect();
    json!({"nodes": node_rows, "painted": run_rows})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pass with `ui` drawn in a panel `width` points wide; the runs it painted.
    fn painted_in(width: f32, ui: impl FnOnce(&mut egui::Ui)) -> Vec<Run> {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
        let mut runs = Vec::new();
        let mut ui = Some(ui);
        let mut output = ctx.run_ui(input, |root| {
            let rect = Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(width, 200.0));
            let mut child = root.new_child(egui::UiBuilder::new().max_rect(rect));
            child.set_clip_rect(rect);
            if let Some(ui) = ui.take() {
                ui(&mut child);
            }
            runs = painted_runs(root.ctx());
        });
        output.textures_delta.clear();
        runs
    }

    #[test]
    fn a_label_cut_to_its_room_reads_as_cut_and_a_whole_one_does_not() {
        let long = "a long title that never fits in a narrow gap";
        let narrow = painted_in(60.0, |ui| {
            ui.add(egui::Label::new(long).truncate());
        });
        let cut = narrow.iter().find(|r| r.full == long).expect("the label painted");
        assert!(cut.cut(), "cut to 60 points it shows {:?}", cut.shown);
        let wide = painted_in(700.0, |ui| {
            ui.add(egui::Label::new(long).truncate());
        });
        let whole = wide.iter().find(|r| r.full == long).expect("the label painted");
        assert!(!whole.cut() && whole.clipped() == [0.0; 4], "it fits in 700 points: {whole:?}");
    }

    #[test]
    fn text_past_its_clip_says_how_far_and_text_out_of_view_is_left_out() {
        let runs = painted_in(60.0, |ui| {
            ui.add(egui::Label::new("/home/someone/a/very/long/path/to/tokigami-cli").wrap_mode(egui::TextWrapMode::Extend));
            let far = ui.painter().with_clip_rect(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(5.0, 5.0)));
            far.text(egui::pos2(400.0, 400.0), egui::Align2::LEFT_TOP, "never seen", egui::FontId::default(), egui::Color32::WHITE);
        });
        let path = runs.iter().find(|r| r.full.ends_with("tokigami-cli")).expect("the path painted");
        assert!(path.clipped()[2] > 0.0, "the path runs past the right edge: {path:?}");
        assert!(!runs.iter().any(|r| r.full == "never seen"), "a run outside its clip is not shown");
    }

    #[test]
    fn a_cut_run_belongs_to_the_text_it_was_cut_from() {
        let run = |shown: &str| Run { shown: shown.into(), full: shown.into(), rect: Rect::NOTHING, clip: Rect::NOTHING, elided: false };
        assert!(cut_from(&run("Toki…"), "Tokigami"));
        assert!(!cut_from(&run("Toki…"), "Edit"));
        assert!(!cut_from(&run("…"), "Tokigami"), "an ellipsis alone names nothing");
        // a button written with its ellipsis is not cut
        assert!(!cut_from(&run("Browse…"), "Browse…"));
        assert!(!run("Browse…").cut());
        // a galley laid out whole and cut by egui knows its full text
        assert!(Run { full: "Tokigami".into(), ..run("Toki…") }.cut());
    }
}
