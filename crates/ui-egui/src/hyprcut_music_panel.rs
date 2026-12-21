//! Fit music, what Jesper sees (Jesper Makes fork, 16 Dec 2026). The plan and the record:
//! our design notes on music fit, 16 Dec 2026.
//!
//! FilmCraft can already fit a music clip to a new length: cut at beats that match, intro and
//! outro kept, a crossfade at each joint (`crates/engine/src/remix.rs`). Here it becomes findable:
//!
//! - the sound panel's Duration section (a music clip): a length field, To film end, To range,
//!   Fill gap, the Cuts and Freedom sliders, Undo Fit and a line with what came out;
//! - the Fit Music Tool on its own button in the Tools panel, out of the Ripple flyout;
//! - right-click on a sound clip: a Fit Music submenu that fits at once (To film end, To range,
//!   Fill gap, Length… in a small dialog), opens fit mode on the timeline, or undoes the fit.
//!
//! The joint marks and the "fitted" tag on the clip are drawn by `hyprcut_timeline.rs`. Every fit
//! starts through [`crate::hyprcut_music_fit::request_with`], which works off the UI thread; Undo
//! Fit runs `clip.remix.revert`, which reads no media. Everything acts only with the skin on.
//!
//! Hooks: `panels/essential_sound.rs` (two lines: [`frame`] and [`section`]), `panels/tools.rs`
//! ([`tool_groups`]), `panels/timeline/menus.rs` ([`clip_menu`]), `app/frame.rs` ([`dialog`]),
//! and `automation.rs`, so every automation and screen reader name is the name a person sees.
//!
//! Automation ids: `essentialSound.fit.length`, `.fit.apply`, `.fit.videoEnd`, `.fit.range`,
//! `.fit.gap`, `.fit.cuts`, `.fit.freedom`, `.fit.undo`, `.fit.result`, and in the clip menu
//! `timeline.clipMenu.hyprcut.fitMusic` (the submenu), `.hyprcut.fit.<videoEnd|range|gap|length|
//! open>` and `.hyprcut.undoFit`; the length dialog `fitLength.length`, `.fit`, `.cancel`.

use std::collections::HashMap;
use std::sync::Mutex;

use filmcraft_project::{ClipId, TrackItem, TrackKind};
use filmcraft_render::remix::{Remix, is_remixed};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::automation::Registry;
use crate::hyprcut::Tokens;
use crate::hyprcut_music_fit::{FitOpts, Target};
use crate::state::Tool;

/// The longest length the field takes: ten hours.
const MAX_SECONDS: f64 = 36_000.0;

/// What the panel asked for this frame; run at the start of the next one, where the app is at hand.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Fit(ClipId, Target, FitOpts),
    Undo(ClipId),
}

/// What the section needs from the film, read at the start of the panel's frame.
#[derive(Clone, Debug, Default)]
struct Facts {
    /// Where the last picture clip ends.
    video_end: Option<Tick>,
    /// The marked In to Out, when both are set and Out is after In.
    range: Option<(Tick, Tick)>,
    /// For each selected clip: where the next clip on its track starts.
    gap_end: HashMap<u64, Tick>,
}

/// The section's own fields for the clip it shows.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    clip: ClipId,
    /// The clip's length when the field was last filled from it.
    seen: Tick,
    text: String,
    segments: f64,
    variations: f64,
}

fn facts_id() -> egui::Id {
    egui::Id::unique("hyprcut-music-fit-facts")
}
fn acts_id() -> egui::Id {
    egui::Id::unique("hyprcut-music-fit-acts")
}
fn draft_id() -> egui::Id {
    egui::Id::unique("hyprcut-music-fit-draft")
}
fn focus_id() -> egui::Id {
    egui::Id::unique("hyprcut-music-fit-focus")
}

/// The tempo of each clip's music, as the last fit found it. The clip's stored fit has no tempo.
static BPM: Mutex<Option<HashMap<u64, f64>>> = Mutex::new(None);

/// Called by whoever finishes a fit (`hyprcut_music_fit.rs`), so the result line can say the tempo.
pub fn remember_bpm(clip: ClipId, bpm: f64) {
    if !bpm.is_finite() {
        return;
    }
    if let Ok(mut g) = BPM.lock() {
        g.get_or_insert_with(HashMap::new).insert(clip.0, bpm);
    }
}

pub fn bpm_of(clip: ClipId) -> Option<f64> {
    BPM.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&clip.0).copied()))
}

// --- lengths ---------------------------------------------------------------------------------------

/// A length as he reads it: `m:ss`, or `h:mm:ss` from an hour, rounded to the second.
pub fn mmss(seconds: f64) -> String {
    let s = if seconds.is_finite() { seconds.max(0.0).round() as u64 } else { 0 };
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// A typed length in seconds: `1:30`, `1:02:03`, `90`, `90s`, `1:30.5`. `None` for anything else,
/// for zero and for more than ten hours.
pub fn parse_length(text: &str) -> Option<f64> {
    let t = text.trim();
    let t = t.strip_suffix('s').unwrap_or(t).trim();
    if t.is_empty() {
        return None;
    }
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut total = 0.0;
    for (i, p) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let v: f64 = if last { p.trim().parse().ok()? } else { p.trim().parse::<u32>().ok()?.into() };
        if !v.is_finite() || v < 0.0 || (i > 0 && v >= 60.0) {
            return None;
        }
        total = total * 60.0 + v;
    }
    (total > 0.0 && total <= MAX_SECONDS).then_some(total)
}

/// The result line for a fitted clip: "6:00 to 1:00, 2 joints, 111 BPM".
pub fn result_line(original: f64, now: f64, joints: usize, bpm: Option<f64>) -> String {
    let joints = if joints == 1 { tl!("1 joint").to_string() } else { tlf!("{n} joints", n = joints) };
    let mut s = tlf!("{from} to {to}", from = mmss(original), to = mmss(now));
    s.push_str(", ");
    s.push_str(&joints);
    if let Some(b) = bpm {
        s.push_str(&format!(", {b:.0} BPM"));
    }
    s
}

// --- the sound panel -------------------------------------------------------------------------------

/// Hook, top of `essential_sound::show`: run what the section asked for last frame, then read what
/// it needs from the film for this one.
pub fn frame(app: &mut FilmcraftApp, ui: &egui::Ui) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let acts: Vec<Act> = ui.data_mut(|d| d.remove_temp(acts_id())).unwrap_or_default();
    for act in acts {
        match act {
            Act::Fit(clip, target, opts) => crate::hyprcut_music_fit::request_with(app, clip, target, opts.segments, opts.variations),
            Act::Undo(clip) => {
                if let Err(e) = app.session.execute("clip.remix.revert", json!({"clip": clip.0})) {
                    app.ui.status = e.to_string();
                }
            }
        }
    }
    let clips = filmcraft_engine::essential_sound::targets(&app.session, &serde_json::Value::Null);
    let facts = app.session.active_sequence().map(|seq| facts_of(seq, &clips)).unwrap_or_default();
    ui.data_mut(|d| d.insert_temp(facts_id(), facts));
}

fn facts_of(seq: &filmcraft_project::Sequence, clips: &[ClipId]) -> Facts {
    let video_end = seq.video_tracks.iter().flat_map(|t| t.items.iter()).map(TrackItem::end).max();
    let range = match (seq.mark_in, seq.mark_out) {
        (Some(a), Some(b)) if b > a => Some((a, b)),
        _ => None,
    };
    let mut gap_end = HashMap::new();
    for c in clips {
        if let Some((tid, it)) = seq.find_item(*c)
            && let Some(tr) = seq.track(tid)
            && let Some(next) = tr.items.iter().filter(|i| i.id != it.id && i.start >= it.start).map(|i| i.start).min()
        {
            gap_end.insert(c.0, next);
        }
    }
    Facts { video_end, range, gap_end }
}

/// The length each one-click target would give `it`, or why it cannot.
fn targets(f: &Facts, it: &TrackItem) -> [(Target, &'static str, &'static str, Result<Tick, &'static str>); 3] {
    let end = match f.video_end {
        None => Err("There is no picture in the film"),
        Some(e) if e <= it.start => Err("The picture ends before this music starts"),
        Some(e) => Ok(e - it.start),
    };
    let range = f.range.map(|(a, b)| b - a).ok_or("Mark an In and an Out first");
    let gap = match f.gap_end.get(&it.id.0) {
        None => Err("Nothing comes after this music on its track"),
        Some(n) if *n <= it.start => Err("Nothing comes after this music on its track"),
        Some(n) => Ok(*n - it.start),
    };
    [(Target::VideoEnd, "videoEnd", "To film end", end), (Target::Range, "range", "To range", range), (Target::Gap, "gap", "Fill gap", gap)]
}

/// Hook, the Duration section of `essential_sound.rs` (a music clip): fit it to a length.
pub fn section(ui: &mut egui::Ui, auto: &mut Registry, t: &Tokens, items: &[TrackItem]) {
    let [it] = items else {
        ui.label(egui::RichText::new(tl!("Select one music clip to fit it to a length.")).color(t.text_dim).size(11.5));
        return;
    };
    let facts: Facts = ui.data(|d| d.get_temp(facts_id())).unwrap_or_default();
    let rm = if is_remixed(it) { Remix::of(it) } else { None };
    let busy = crate::hyprcut_music_fit::busy(it.id);
    let mut draft = ui.data(|d| d.get_temp::<Draft>(draft_id())).filter(|d| d.clip == it.id);
    let length_id = egui::Id::unique(("hyprcut-music-fit-length", it.id.0));
    let typing = ui.ctx().memory(|m| m.has_focus(length_id));
    let mut d = match draft.take() {
        Some(d) if d.seen == it.duration || typing => d,
        _ => Draft {
            clip: it.id,
            seen: it.duration,
            text: mmss(rm.as_ref().map_or(it.duration, |r| r.target).seconds()),
            segments: rm.as_ref().map_or(50.0, |r| r.segments),
            variations: rm.as_ref().map_or(50.0, |r| r.variations),
        },
    };
    let opts = |d: &Draft| FitOpts { segments: Some(d.segments), variations: Some(d.variations) };
    let mut acts: Vec<Act> = Vec::new();
    let busy_why = tl!("Fitting music…");
    ui.label(egui::RichText::new(tl!("Make the music this long. It is cut at beats that match; the start and the end stay.")).color(t.text_dim).size(11.5));
    ui.add_space(4.0);
    // the length field and Fit
    let parsed = parse_length(&d.text);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Length")).color(t.text_dim).size(12.0));
        let field = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut d.text).id(length_id).desired_width(70.0).hint_text("1:30"));
        auto.add_response("essentialSound.fit.length", &field, "Length");
        if ui.data_mut(|m| m.remove_temp::<bool>(focus_id())).unwrap_or(false) {
            field.request_focus();
        }
        let why = if busy {
            Some(busy_why)
        } else if parsed.is_none() {
            Some(tl!("Type a length like 1:30"))
        } else {
            None
        };
        let fit = ui.add_enabled(why.is_none(), egui::Button::new(tl!("Fit")));
        let fit = match why {
            Some(w) => fit.on_disabled_hover_text(w),
            None => fit.on_hover_text(tl!("Fit the music to the length in the field")),
        };
        auto.add_response("essentialSound.fit.apply", &fit, &named(tl!("Fit"), why));
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (fit.clicked() || entered)
            && why.is_none()
            && let Some(s) = parsed
        {
            acts.push(Act::Fit(it.id, Target::Seconds(s), opts(&d)));
        }
    });
    // the one-click targets
    ui.horizontal_wrapped(|ui| {
        for (target, key, label, len) in targets(&facts, it) {
            let label = crate::i18n::t(label);
            let why = if busy { Some(busy_why) } else { len.err().map(crate::i18n::t) };
            let b = ui.add_enabled(why.is_none(), egui::Button::new(label));
            let b = match (why, len) {
                (Some(w), _) => b.on_disabled_hover_text(w),
                (None, Ok(l)) => b.on_hover_text(tlf!("Fit the music to {length}", length = mmss(l.seconds()))),
                (None, Err(_)) => b,
            };
            auto.add_response(&format!("essentialSound.fit.{key}"), &b, &named(label, why));
            if b.clicked() && why.is_none() {
                acts.push(Act::Fit(it.id, target, opts(&d)));
            }
        }
    });
    ui.add_space(4.0);
    // the sliders: a change re-fits a fitted clip to the length it has
    let target_now = rm.as_ref().map(|r| r.target.seconds());
    for (key, label, tip, value) in [
        ("cuts", tl!("Cuts"), tl!("How many joints: left one, right up to three"), &mut d.segments),
        ("freedom", tl!("Freedom"), tl!("How far a joint may move to find beats that match better"), &mut d.variations),
    ] {
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 18.0], egui::Label::new(egui::RichText::new(label).color(t.text_dim).size(12.0)));
            let s = ui.add_enabled(!busy, egui::Slider::new(value, 0.0..=100.0).step_by(1.0).show_value(true)).on_hover_text(tip);
            auto.add_response(&format!("essentialSound.fit.{key}"), &s, label);
            let done = s.drag_stopped() || (s.changed() && !s.dragged());
            if done && let Some(secs) = target_now {
                acts.push(Act::Fit(it.id, Target::Seconds(secs), FitOpts::default()));
            }
        });
    }
    // every fit asked for here carries both sliders as they stand now
    for a in &mut acts {
        if let Act::Fit(_, _, o) = a {
            *o = opts(&d);
        }
    }
    ui.add_space(4.0);
    // Undo Fit and the result line
    let why = if busy {
        Some(busy_why)
    } else if rm.is_none() {
        Some(tl!("This music is not fitted"))
    } else {
        None
    };
    let undo = ui.add_enabled(why.is_none(), egui::Button::new(tl!("Undo Fit")));
    let undo = match why {
        Some(w) => undo.on_disabled_hover_text(w),
        None => undo.on_hover_text(tl!("Back to the music as it was")),
    };
    auto.add_response("essentialSound.fit.undo", &undo, &named(tl!("Undo Fit"), why));
    if undo.clicked() && why.is_none() {
        acts.push(Act::Undo(it.id));
    }
    let line = if busy {
        busy_why.to_string()
    } else if let Some(r) = &rm {
        result_line(r.original.seconds(), it.duration.seconds(), r.pieces.len().saturating_sub(1), bpm_of(it.id))
    } else {
        tlf!("Not fitted: the music plays as it is, {length}", length = mmss(it.duration.seconds()))
    };
    let shown = ui.label(egui::RichText::new(&line).color(if rm.is_some() || busy { t.text } else { t.text_faint }).size(12.0));
    auto.add_response("essentialSound.fit.result", &shown, &line);
    // the line changes away from focus when a fit lands: say it
    if ui.ctx().has_accesskit_node(shown.id) {
        ui.ctx().accesskit_node_builder(shown.id, |n| n.set_live(egui::accesskit::Live::Polite));
    }
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    }
    if !acts.is_empty() {
        ui.data_mut(|m| {
            let mut all: Vec<Act> = m.get_temp(acts_id()).unwrap_or_default();
            all.extend(acts);
            m.insert_temp(acts_id(), all);
        });
        ui.ctx().request_repaint();
    }
    ui.data_mut(|m| m.insert_temp(draft_id(), d));
}

/// An accessible name that starts with the visible label and, when the control is off, says why.
fn named(label: &str, why: Option<&str>) -> String {
    match why {
        Some(w) => format!("{label}: {w}"),
        None => label.to_string(),
    }
}

// --- the tool --------------------------------------------------------------------------------------

/// Hook, `panels/tools.rs`: the Fit Music Tool gets its own button, after the Ripple group it sat in.
pub fn tool_groups(stock: Vec<Vec<Tool>>) -> Vec<Vec<Tool>> {
    own_button(stock, crate::hyprcut::enabled())
}

fn own_button(stock: Vec<Vec<Tool>>, on: bool) -> Vec<Vec<Tool>> {
    if !on {
        return stock;
    }
    let mut out = Vec::with_capacity(stock.len() + 1);
    let mut placed = false;
    for mut g in stock {
        let had = g.contains(&Tool::Remix);
        g.retain(|t| *t != Tool::Remix);
        if !g.is_empty() {
            out.push(g);
        }
        if had && !placed {
            out.push(vec![Tool::Remix]);
            placed = true;
        }
    }
    if !placed {
        out.push(vec![Tool::Remix]);
    }
    out
}

// --- the clip menu ---------------------------------------------------------------------------------

/// What a menu row asked for that needs the window (a dialog, the sound panel): menu rows are
/// commands since the 16 Dec merge, so the row's command leaves it here and [`dialog`] takes it.
static ASKED: std::sync::Mutex<Option<(ClipId, bool)>> = std::sync::Mutex::new(None);

/// The UI commands of the clip menu's rows that are not engine commands.
pub const ASK_LENGTH: &str = "hyprcut.music.askLength";
pub const OPEN_FIT: &str = "hyprcut.music.openFit";

/// A row of the Fit Music submenu ran its command: `true` when it was one of ours.
pub fn menu_command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() || (id != ASK_LENGTH && id != OPEN_FIT) {
        return None;
    }
    let clip = ClipId(params["clip"].as_u64()?);
    let _ = app;
    if let Ok(mut asked) = ASKED.lock() {
        *asked = Some((clip, id == ASK_LENGTH));
    }
    Some(Ok(json!({"clip": clip.0})))
}

/// Hook, the timeline's clip menu (`panels/timeline/menus.rs`, after Multi-Camera): a Fit Music
/// submenu on the first selected sound clip. Its lengths fit at once (To film end, To range, Fill
/// gap, a typed length); "Open fit mode" opens the tall lane (`hyprcut_fit_lane.rs`); Undo Fit on a
/// fitted clip. `None` with the skin off or no sound clip selected.
pub fn clip_menu(app: &FilmcraftApp, picked: &[&TrackItem]) -> Option<craft::menu::Node> {
    use craft::keymap::CommandRef;
    use craft::menu::{Item, Node};
    if !crate::hyprcut::enabled() {
        return None;
    }
    let seq = app.session.active_sequence()?;
    let it = picked.iter().copied().find(|it| seq.find_item(it.id).and_then(|(t, _)| seq.track(t)).is_some_and(|t| t.kind == TrackKind::Audio)).cloned()?;
    let facts = facts_of(seq, &[it.id]);
    let (clip, typed, fitted, busy) = (it.id, it.essential.as_ref().map(|e| e.kind), is_remixed(&it), crate::hyprcut_music_fit::busy(it.id));
    let mut rows: Vec<Node> = Vec::new();
    for (target, key, label, len) in targets(&facts, &it) {
        let label = crate::i18n::t(label);
        let text = match len {
            Ok(l) => format!("{label}   {}", mmss(l.seconds())),
            Err(_) => label.to_string(),
        };
        let item = Item::new(CommandRef::with_params("hyprcut.music.fit", target.params(clip)), text).key(format!("timeline.clipMenu.hyprcut.fit.{key}"));
        rows.push(Node::from(item.enabled(!busy && len.is_ok())));
    }
    rows.push(Node::from(
        Item::new(CommandRef::with_params(ASK_LENGTH, json!({"clip": clip.0})), tl!("Length…").to_string())
            .key("timeline.clipMenu.hyprcut.fit.length")
            .enabled(!busy),
    ));
    let other = typed.filter(|k| *k != filmcraft_project::essential::AudioType::Music);
    rows.push(Node::from(
        Item::new(CommandRef::with_params(OPEN_FIT, json!({"clip": clip.0})), tl!("Open fit mode").to_string())
            .key("timeline.clipMenu.hyprcut.fit.open")
            .enabled(other.is_none()),
    ));
    if fitted {
        rows.push(Node::from(
            Item::new(CommandRef::with_params("clip.remix.revert", json!({"clip": clip.0})), tl!("Undo Fit").to_string())
                .key("timeline.clipMenu.hyprcut.undoFit")
                .enabled(!busy),
        ));
    }
    Some(Node::submenu(tl!("Fit Music").to_string(), rows).keyed("timeline.clipMenu.hyprcut.fitMusic"))
}

/// A row asked for the length dialog or the sound panel: do it, with the window at hand.
fn take_asked(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some((clip, ask)) = ASKED.lock().ok().and_then(|mut a| a.take()) else { return };
    let Some(it) = app.session.active_sequence().and_then(|q| q.find_item(clip)).map(|(_, it)| it.clone()) else { return };
    if ask {
        let ask = Ask { clip, text: mmss(it.duration.seconds()), focus: true };
        ctx.data_mut(|d| d.insert_temp(ask_id(), Some(ask)));
    } else {
        let _ = ctx;
        open_fit_mode(app, clip, it.essential.is_none());
    }
}

/// The length dialog the clip menu's Length… opens.
#[derive(Clone, Debug, PartialEq)]
struct Ask {
    clip: ClipId,
    text: String,
    focus: bool,
}

fn ask_id() -> egui::Id {
    egui::Id::unique("hyprcut-music-fit-ask")
}

/// Hook, `app/frame.rs` with the other dialogs: the Fit Music to a Length dialog, when open.
/// Automation ids `fitLength.length`, `fitLength.fit`, `fitLength.cancel`.
pub fn dialog(app: &mut FilmcraftApp, ctx: &egui::Context) {
    take_asked(app, ctx);
    let Some(Some(mut a)) = ctx.data(|d| d.get_temp::<Option<Ask>>(ask_id())) else { return };
    let mut close = crate::hyprcut_widgets::escape_closes(ctx);
    let mut fit = None;
    let parsed = parse_length(&a.text);
    egui::Window::new(tl!("Fit Music to a Length"))
        .id(egui::Id::unique("hyprcut-music-fit-ask-window"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(crate::hyprcut_widgets::dialog_center(ctx))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tl!("Length"));
                let field = ui.add(egui::TextEdit::singleline(&mut a.text).desired_width(90.0).hint_text("1:30"));
                app.auto.add_response("fitLength.length", &field, "Length");
                if std::mem::take(&mut a.focus) {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    fit = parsed;
                }
            });
            ui.label(egui::RichText::new(tl!("Minutes and seconds, like 1:30. It is cut at beats that match.")).weak().small());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let c = ui.button(tl!("Cancel"));
                app.auto.add_response("fitLength.cancel", &c, "Cancel");
                close |= c.clicked();
                let why = parsed.is_none().then(|| tl!("Type a length like 1:30"));
                let f = ui.add_enabled(why.is_none(), egui::Button::new(tl!("Fit")));
                let f = match why {
                    Some(w) => f.on_disabled_hover_text(w),
                    None => f,
                };
                app.auto.add_response("fitLength.fit", &f, &named(tl!("Fit"), why));
                if f.clicked() {
                    fit = parsed;
                }
            });
        });
    if let Some(s) = fit {
        crate::hyprcut_music_fit::request(app, a.clip, Target::Seconds(s));
        close = true;
    }
    ctx.data_mut(|d| d.insert_temp(ask_id(), if close { None } else { Some(a) }));
}

/// Open fit mode on `clip`. A clip with no audio type becomes music first (one undo step), since
/// fitting is music's.
fn open_fit_mode(app: &mut FilmcraftApp, clip: ClipId, untyped: bool) {
    if untyped && let Err(e) = app.session.execute("essentialSound.setType", json!({"type": "music", "clips": [clip.0]})) {
        app.ui.status = e.to_string();
        return;
    }
    crate::hyprcut_fit_lane::open(app, clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_fit_reads_lengths_the_way_he_types_them() {
        assert_eq!(parse_length("1:30"), Some(90.0));
        assert_eq!(parse_length(" 90s "), Some(90.0));
        assert_eq!(parse_length("1:02:03"), Some(3723.0));
        assert_eq!(parse_length("0:59.5"), Some(59.5));
        for bad in ["", "0", "0:00", "1:75", "abc", "-5", "1:2:3:4", "11:00:00", "1::0"] {
            assert_eq!(parse_length(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn hyprcut_fit_lengths_read_back_as_typed() {
        for s in ["0:05", "1:00", "6:00", "59:59", "1:00:00", "2:03:04"] {
            assert_eq!(parse_length(s).map(mmss).as_deref(), Some(s));
        }
        assert_eq!(mmss(59.89), "1:00", "a fit a little short of the minute reads as the minute");
    }

    #[test]
    fn hyprcut_fit_tool_stands_alone_and_no_tool_is_lost() {
        let stock = Tool::groups();
        assert_eq!(own_button(stock.clone(), false), stock, "stock with the skin off");
        let ours = own_button(stock.clone(), true);
        assert!(ours.contains(&vec![Tool::Remix]));
        let count = |g: &[Vec<Tool>]| g.iter().flatten().count();
        assert_eq!(count(&ours), count(&stock), "every tool once");
        let ripple = ours.iter().position(|g| g.contains(&Tool::Ripple)).unwrap_or(usize::MAX);
        assert_eq!(ours.get(ripple + 1), Some(&vec![Tool::Remix]), "right after the group it came from");
    }

    #[test]
    fn hyprcut_fit_targets_say_why_they_are_off() {
        let it = crate::hyprcut_widgets::test_clip(1, 1000.0, 2000.0); // 10 s to 20 s
        let none = targets(&Facts::default(), &it);
        assert!(none.iter().all(|(_, _, _, r)| r.is_err()));
        let f = Facts {
            video_end: Some(Tick::from_seconds_f64(70.0)),
            range: Some((Tick::from_seconds_f64(5.0), Tick::from_seconds_f64(35.0))),
            gap_end: HashMap::from([(it.id.0, Tick::from_seconds_f64(40.0))]),
        };
        let got: Vec<f64> = targets(&f, &it).iter().filter_map(|(_, _, _, r)| r.ok()).map(Tick::seconds).collect();
        assert_eq!(got, vec![60.0, 30.0, 30.0], "film end and gap from the clip's start, range its own length");
    }
}
