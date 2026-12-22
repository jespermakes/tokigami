//! Every dialog's buttons answered from the keyboard (Jesper, 15 Dec 2026: "every dialog box must
//! let me pick one of the options with the keyboard").
//!
//! Stock FilmCraft draws a dialog's buttons with nothing focused, so besides Escape the only way
//! to answer is the mouse. Ours, for every dialog at once and without touching the dialogs:
//!
//! - when a dialog opens with nothing of its own focused, its default button gets focus: Save in
//!   the Save Project prompt, else OK, Done and the like, else Cancel. Never a button that throws
//!   work away (Don't Save, Replace, Delete, Revert's Yes): those are not on the default list;
//! - Left/Right move between the buttons and wrap around inside the row. Since the 16 Dec merge
//!   Tab and Shift+Tab are craft's: they walk every control of the dialog and stay inside it;
//! - Enter or Space presses the focused button (egui's own button handling); Escape still cancels;
//! - the focused button is filled in the Tokigami seal red with its label in dark ink, so it shows
//!   on every button style (Jesper, 16 Dec 2026: a ring around it is bad design, the active
//!   button should just be another colour, the red in Tokigami).
//!
//! How a button row is found: the access tree (craft's dialogs) and our automation registry (our
//! panels) name every widget drawn this frame, by its egui id; egui gives its rect and layer. A
//! row is the focusable widgets on one line with one of the [`ROW_MARKS`] buttons, on a layer
//! that floats above the dock (a dialog window or modal).
//!
//! craft's input hook hands each key to the focused component, so the row's buttons claim Left
//! and Right (`craft::ui::runtime::keys::claim`) and [`before`] reads them back. Two hooks in
//! `app/frame.rs`: [`before`] at the start of the pass, [`after`] once every dialog is drawn.
//!
//! The access tree is on while a craft dialog is open (19 Dec 2026). Since PERF-LM
//! (`hyprcut_access_tree`) the tree is built only for a screen reader or an agent, and a window
//! with no control channel (the public launcher) never built it. On a desktop with accessibility
//! off, Omarchy's default, craft's dialogs then had no names, no row was found, and the save prompt
//! on quit showed no default and ignored the arrows (our design notes on dialog keys, 19 Dec 2026).
//! Now [`after`] turns the tree on while craft's dialog host holds a dialog and off again when it
//! closes, and the gate keeps it on meanwhile ([`wants_tree`]). The tree costs a pass while it
//! is on, which is fine while a dialog is up and nobody is cutting.

use egui::{Context, FocusDirection, Id, LayerId, Order};

use crate::FilmcraftApp as App;

/// The labels that mark a row of dialog buttons.
const ROW_MARKS: [&str; 8] = ["Cancel", "OK", "Done", "Close", "No", "Not Now", "Keep Existing Settings", "Continue"];
/// The default button, first enabled match wins; Cancel when none matches. Revert's Yes is left
/// out on purpose: it throws the changes away, so No is its default.
const DEFAULTS: [&str; 12] =
    ["Save", "Save Project", "OK", "Done", "Export", "Recover", "Keep Existing Settings", "Add and apply", "Add color", "Link", "No", "Close"];

#[derive(Clone, Default)]
struct Row {
    layer: Option<LayerId>,
    /// Left to right: the egui id and whether it is enabled.
    buttons: Vec<(Id, bool)>,
    rects: Vec<egui::Rect>,
    /// The visible labels, to write again on the red fill.
    labels: Vec<String>,
    default: usize,
    /// The dialog opened and its default button has not had focus yet (on its first frame egui
    /// draws a new window invisibly, to size it, and its buttons are not yet enabled).
    pending: bool,
}

fn row_id() -> Id {
    Id::unique("hyprcut-dialog-keys-row")
}

/// Start of the UI pass: the row drawn last frame takes Left and Right while one of its buttons
/// has focus.
pub fn before(_app: &App, ctx: &Context) {
    if !crate::hyprcut::enabled() || ctx.current_pass_index() != 0 {
        return;
    }
    let row: Row = ctx.data(|d| d.get_temp(row_id())).unwrap_or_default();
    if row.buttons.is_empty() {
        return;
    }
    let focused = ctx.memory(|m| m.focused());
    let at = match focused {
        None => None,
        Some(f) => match row.buttons.iter().position(|(id, _)| *id == f) {
            Some(p) => Some(p),
            None => return, // a field in the dialog (or something else) has the keys
        },
    };
    // craft's input hook routes keys to the focused component: Left and Right come back as the
    // chords the focused button claimed last pass ([`claim`])
    let Some(f) = focused else { return };
    let back = craft::ui::runtime::keys::take_claimed(ctx, f, chord(craft::keymap::Key::Left));
    let fwd = craft::ui::runtime::keys::take_claimed(ctx, f, chord(craft::keymap::Key::Right));
    if !(back || fwd) {
        return;
    }
    ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    let step = if fwd { 1 } else { -1 };
    let target = match at {
        None => Some(row.default),
        Some(p) => step_from(&row, p, step),
    };
    if let Some((id, _)) = target.and_then(|t| row.buttons.get(t)) {
        ctx.memory_mut(|m| m.request_focus(*id));
    }
}

fn chord(key: craft::keymap::Key) -> craft::keymap::Chord {
    craft::keymap::Chord::new(craft::keymap::Mods::default(), key)
}

/// Each button of the row claims Left and Right for the next pass while it has focus, so craft's
/// input hook hands them to [`before`] instead of its own focus step.
fn claim(ctx: &Context, row: &Row) {
    for (id, _) in &row.buttons {
        for key in [craft::keymap::Key::Left, craft::keymap::Key::Right] {
            craft::ui::runtime::keys::claim(ctx, *id, chord(key));
        }
    }
}

/// The next enabled button from `from`, wrapping around.
fn step_from(row: &Row, from: usize, step: i32) -> Option<usize> {
    let n = row.buttons.len() as i32;
    let mut to = from as i32;
    for _ in 0..n {
        to = (to + step).rem_euclid(n);
        if row.buttons[to as usize].1 {
            return Some(to as usize);
        }
    }
    None
}

/// After every dialog is drawn: find the top dialog's button row, remember it for the next
/// pass, and give its default button focus when the dialog has just opened.
pub fn after(app: &App, ctx: &Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let found = find_row(app, ctx);
    // the updater's prompts stand on a host of their own, the error window on none
    #[cfg(not(target_arch = "wasm32"))]
    let updater = app.updates_rt.dialogs.stack().ids().count();
    #[cfg(target_arch = "wasm32")]
    let updater = 0;
    keep_tree(ctx, updater + usize::from(app.ui_error.is_some()), found.is_none());
    let was: Row = ctx.data(|d| d.get_temp(row_id())).unwrap_or_default();
    let Some(row) = found else {
        ctx.data_mut(|d| d.remove::<Row>(row_id()));
        return;
    };
    let mut row = row;
    // a new dialog is a new layer; its row may change shape while it draws (a field turns on)
    let opened = was.layer != row.layer;
    row.pending = opened || was.pending;
    if row.pending {
        let focused = ctx.memory(|m| m.focused());
        // a dialog that focuses its own field (a name to type) keeps it
        let own = focused.is_some_and(|f| ctx.viewport(|v| v.this_pass.widgets.get(f).map(|w| w.layer_id)) == row.layer);
        if own {
            row.pending = false;
        } else if let Some((id, true)) = row.buttons.get(row.default) {
            ctx.memory_mut(|m| m.request_focus(*id));
            row.pending = false;
        }
    }
    mark_focused(ctx, &row);
    claim(ctx, &row);
    ctx.data_mut(|d| d.insert_temp(row_id(), row));
}

/// What [`keep_tree`] knows between passes, in the context's data.
#[derive(Clone, Copy, Default)]
struct Tree {
    /// A craft dialog is open on the main window: its buttons are named only in the access tree.
    wanted: bool,
    /// [`keep_tree`] turned the tree on: nobody else had it, so it goes off when the dialogs close.
    turned_on: bool,
    /// How many dialogs the host held last pass: a dialog over another one settles anew.
    open: usize,
    /// Passes run since the number of open dialogs changed, up to [`SETTLE_PASSES`].
    passes: u32,
}

/// Passes a new dialog may run without input: one turns the tree on, one builds it, one reads it
/// and focuses the default, one shows the red fill. A dialog with no button row stops there.
const SETTLE_PASSES: u32 = 4;

fn tree_id() -> Id {
    Id::unique("hyprcut-dialog-keys-tree")
}

/// Whether an open dialog needs the access tree: the gate in `hyprcut_access_tree` keeps it on.
pub fn wants_tree(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<Tree>(tree_id())).is_some_and(|t| t.wanted)
}

/// The tree on while craft's main dialog host holds a dialog or `others` are open (the
/// updater's prompts on their own host, the error window on none), off again once none is, if it was
/// off before. `searching`: no row yet, so the passes that build and settle the tree must run
/// even when no input comes (a new tree is read one pass after the pass that built it), for at
/// most [`SETTLE_PASSES`] passes after a dialog opens.
fn keep_tree(ctx: &Context, others: usize, searching: bool) {
    let open = crate::panels::dialogs::host(ctx).with(|h| h.stack().ids().count()) + others;
    let mut t: Tree = ctx.data(|d| d.get_temp(tree_id())).unwrap_or_default();
    if t.open != open {
        (t.open, t.passes) = (open, 0);
    }
    t.wanted = open > 0;
    if t.wanted {
        if !t.turned_on && craft::ui::runtime::windows::WindowHost::of(ctx).access_tree_view(egui::ViewportId::ROOT).is_none() {
            t.turned_on = true;
        }
        ctx.enable_accesskit();
        if searching && t.passes < SETTLE_PASSES {
            t.passes += 1;
            ctx.request_repaint();
        }
    } else if std::mem::take(&mut t.turned_on) {
        ctx.disable_accesskit();
    }
    ctx.data_mut(|d| d.insert_temp(tree_id(), t));
}

/// The focused button filled in the seal red, its label written again in dark ink, drawn above
/// the dialog: some dialogs style their buttons by hand and egui's own focus look does not show
/// on them. White on the seal red is 3.1:1, under the 4.5:1 text needs; the dark ink is over 6:1.
fn mark_focused(ctx: &Context, row: &Row) {
    let Some(f) = ctx.memory(|m| m.focused()) else { return };
    let Some(at) = row.buttons.iter().position(|(id, _)| *id == f) else { return };
    let (Some(rect), Some(label)) = (row.rects.get(at), row.labels.get(at)) else { return };
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("hyprcut-dialog-keys-focus")));
    let radius = ctx.global_style().visuals.widgets.inactive.corner_radius;
    painter.rect_filled(*rect, radius, crate::hyprcut_brand::SEAL_RED);
    let font = egui::TextStyle::Button.resolve(&ctx.global_style());
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, crate::hyprcut_brand::INK_ON_SEAL_RED);
}

fn find_row(app: &App, ctx: &Context) -> Option<Row> {
    // every focusable widget egui drew this pass, by its rect: many dialogs register their
    // buttons for automation by rect alone, without the egui id
    // and last pass's for what is not drawn yet in this one: the error window is drawn after the
    // `after` hook (`app.rs`), so it is always one pass behind
    let widgets: Vec<(Id, LayerId, egui::Rect, bool)> = ctx.viewport(|v| {
        let now = v.this_pass.widgets.layers().flat_map(|(_, ws)| ws.iter());
        let before = v.prev_pass.widgets.layers().flat_map(|(_, ws)| ws.iter()).filter(|w| v.this_pass.widgets.get(w.id).is_none());
        now.chain(before).filter(|w| w.sense.is_focusable()).map(|w| (w.id, w.layer_id, w.rect, w.enabled)).collect()
    });
    // The labels: since the 16 Dec merge most dialogs are craft's, whose buttons carry their name in
    // the access tree (a node's id is its widget's egui id) and not in our registry. Our own
    // panels' buttons are still in the registry.
    let mut elements: Vec<(String, (Id, LayerId, egui::Rect, bool))> = Vec::new();
    if let Some(tree) = craft::ui::runtime::windows::WindowHost::of(ctx).access_tree_view(egui::ViewportId::ROOT) {
        for node in tree.keys() {
            let Some(name) = tree.name_of(node) else { continue };
            if let Some(w) = widgets.iter().find(|w| w.0.value() == node.raw()) {
                elements.push((crate::hyprcut_names::shown_owned(name.trim().to_string()), *w));
            }
        }
    }
    let resolve = |e: &crate::automation::Element| -> Option<(String, (Id, LayerId, egui::Rect, bool))> {
        let r = egui::Rect::from_min_size(egui::pos2(e.rect[0], e.rect[1]), egui::vec2(e.rect[2], e.rect[3]));
        widgets
            .iter()
            .find(|w| Some(w.0) == e.response_id || (e.response_id.is_none() && (w.2.min - r.min).length() < 1.0 && (w.2.size() - r.size()).length() < 1.0))
            .map(|w| (e.label.clone(), *w))
    };
    for e in app.auto.all().iter().filter(|e| e.window.is_none()).filter_map(resolve) {
        if !elements.iter().any(|(_, w)| w.0 == e.1.0) {
            elements.push(e);
        }
    }
    // drawing order, so "last drawn" below is the top dialog
    let order = |id: Id| widgets.iter().position(|w| w.0 == id).unwrap_or(usize::MAX);
    elements.sort_by_key(|(_, w)| order(w.0));
    // the last-drawn marked button on a floating layer: the top dialog
    let (_, mark) = *elements.iter().rev().find(|(label, w)| ROW_MARKS.contains(&label.as_str()) && matches!(w.1.order, Order::Middle | Order::Foreground))?;
    let layer = mark.1;
    let mut row: Vec<_> = elements.iter().filter(|(_, w)| w.1 == layer && (w.2.center().y - mark.2.center().y).abs() < 4.0).collect();
    row.sort_by(|a, b| a.1.2.min.x.total_cmp(&b.1.2.min.x));
    row.dedup_by_key(|(_, w)| w.0);
    let default = DEFAULTS
        .iter()
        .find_map(|l| row.iter().position(|(label, w)| label == l && w.3))
        .or_else(|| row.iter().position(|(label, _)| label == "Cancel"))
        .unwrap_or(0);
    Some(Row {
        layer: Some(layer),
        buttons: row.iter().map(|(_, w)| (w.0, w.3)).collect(),
        rects: row.iter().map(|(_, w)| w.2).collect(),
        labels: row.iter().map(|(label, _)| (*label).to_owned()).collect(),
        default,
        pending: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::quit::CloseAnswer;
    use craft::ui::dialog::HostedUnsavedChangesDialog;
    use serde_json::json;

    /// A changed film that has a file, in a window with no control channel and no screen reader,
    /// so the access tree is off (Omarchy's default, and the public launcher), and Quit asked: the
    /// Save Project prompt is open.
    fn quitting() -> (App, Context, tempfile::TempDir) {
        crate::hyprcut::enable();
        let ctx = Context::default();
        crate::framework::install_headless(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("granat.fcproj").to_string_lossy().into_owned();
        let mut session = filmcraft_engine::Session::default();
        session.execute("file.openDemoProject", json!({})).unwrap();
        session.execute("file.saveAs", json!({"path": path})).unwrap();
        session.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        let mut app = App::new(session, &ctx);
        ctx.disable_accesskit();
        assert!(crate::panels::save_prompts::intercept_quit(&mut app, &ctx), "the changed film asks before closing");
        (app, ctx, dir)
    }

    /// One pass of the window: our hooks around craft's dialogs, as `app/frame.rs` runs them.
    fn pass(app: &App, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
        let time = ctx.input(|i| i.time) + 1.0 / 60.0;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 980.0));
        let input = egui::RawInput { events, time: Some(time), screen_rect: Some(screen), focused: true, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            before(app, ui.ctx());
            crate::panels::dialogs::host(ui.ctx()).with(|h| h.run(ui));
            after(app, ui.ctx());
        });
        output.textures_delta.clear();
        output
    }

    /// The passes an idle window runs: while egui asks for another one, at most 30.
    fn settle(app: &App, ctx: &Context) {
        for _ in 0..30 {
            if !pass(app, ctx, Vec::new()).viewport_output.values().any(|v| v.repaint_delay.is_zero()) {
                return;
            }
        }
    }

    /// A key pressed and let go, a pass each.
    fn press(app: &App, ctx: &Context, key: egui::Key) {
        for pressed in [true, false] {
            let event = egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
            pass(app, ctx, vec![event]);
        }
        settle(app, ctx);
    }

    /// The prompt's answer, once it has one.
    fn answer(ctx: &Context) -> Option<CloseAnswer> {
        crate::panels::dialogs::host(ctx).with(|h| h.take::<HostedUnsavedChangesDialog>()).map(|r| r.ok().map_or(CloseAnswer::Cancel, |a| a.answer))
    }

    #[test]
    fn the_quit_prompt_answers_the_keyboard_with_no_access_tree() {
        // Enter on the button the prompt opens with saves: Save is the default, never Don't Save
        let (app, ctx, _dir) = quitting();
        settle(&app, &ctx);
        assert!(ctx.memory(|m| m.focused()).is_some(), "a button of the prompt has focus when it opens");
        press(&app, &ctx, egui::Key::Enter);
        assert!(matches!(answer(&ctx), Some(CloseAnswer::Save)), "Enter saves");

        // Right walks the row (the order is the platform's) and Left walks back; Enter on Cancel cancels
        let (app, ctx, _dir) = quitting();
        settle(&app, &ctx);
        let focused = |ctx: &Context| -> Option<String> {
            let row: Row = ctx.data(|d| d.get_temp(row_id()))?;
            let f = ctx.memory(|m| m.focused())?;
            row.buttons.iter().position(|(id, _)| *id == f).and_then(|at| row.labels.get(at).cloned())
        };
        assert_eq!(focused(&ctx).as_deref(), Some("Save"), "the prompt opens on Save");
        press(&app, &ctx, egui::Key::ArrowRight);
        let next = focused(&ctx);
        assert!(next.is_some() && next.as_deref() != Some("Save"), "Right moves to another button: {next:?}");
        press(&app, &ctx, egui::Key::ArrowLeft);
        assert_eq!(focused(&ctx).as_deref(), Some("Save"), "Left walks back");
        for _ in 0..3 {
            if focused(&ctx).as_deref() == Some("Cancel") {
                break;
            }
            press(&app, &ctx, egui::Key::ArrowRight);
        }
        assert_eq!(focused(&ctx).as_deref(), Some("Cancel"), "Right reaches Cancel");
        press(&app, &ctx, egui::Key::Enter);
        assert!(matches!(answer(&ctx), Some(CloseAnswer::Cancel)), "Enter on Cancel cancels");

        // Escape cancels, and the tree goes off again once the prompt is gone
        let (app, ctx, _dir) = quitting();
        settle(&app, &ctx);
        press(&app, &ctx, egui::Key::Escape);
        assert!(matches!(answer(&ctx), Some(CloseAnswer::Cancel)), "Escape cancels");
        settle(&app, &ctx);
        pass(&app, &ctx, Vec::new());
        assert!(pass(&app, &ctx, Vec::new()).platform_output.accesskit_update.is_none(), "no tree once no dialog is open");
    }

    #[test]
    fn a_dialog_on_the_updaters_own_host_turns_the_tree_on() {
        crate::hyprcut::enable();
        let ctx = Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = App::new(filmcraft_engine::Session::default(), &ctx);
        ctx.disable_accesskit();
        pass(&app, &ctx, Vec::new());
        assert!(!wants_tree(&ctx), "no dialog, no tree");
        let dialog = craft::ui::dialog::UnsavedChangesDialog::new(craft::quit::CloseScope::Quit, "granat");
        app.updates_rt.dialogs.open(HostedUnsavedChangesDialog::new(dialog));
        pass(&app, &ctx, Vec::new());
        assert!(wants_tree(&ctx), "a prompt on the updater's host wants the tree");
    }
}
