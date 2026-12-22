//! The colour page ("the bench", our design notes on the colour page, 14 Dec 2026, direction A).
//!
//! Behind the `Color` tab the dock is not drawn. This page is: the picture and the scope on top, a
//! strip of the film's shots under them, and along the bottom the balance and light sliders, the
//! three wheels and the curve, all visible at once. It grades the shot under the playhead.
//!
//! The picture and the scope are the stock Program monitor and Video Scopes panels; the sliders and
//! the curve are the stock Color Grading widgets, so every change is the same `effects.setParam`
//! the stock panel sends. Ours: the layout, the strip, the wheels, and copy, paste and reset of a
//! shot's grade (`hyprcut.grade.paste`, `hyprcut.grade.reset` in the engine). The scope's tile can
//! show the stock panel instead ("more tools"), without the sections the bench holds: looks, one colour, vignette.
//!
//! Fix the Colours opens from the scope tile (`hyprcut_colorfix.rs`).
//!
//! Hooks: one line in `app/frame.rs`; `pub(crate)` on four items of `panels/lumetri.rs`.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{ClipId, EffectInstance, ItemId, TrackItem};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::dock::PanelKind;
use crate::hyprcut::Tokens;
use crate::panels::lumetri::{self, Ramp};

const GAP: f32 = 6.0;
const STRIP_H: f32 = 96.0;
const TITLE_H: f32 = 26.0;
const EFFECT: &str = "lumetri";

/// One clip of the film, as the strip shows it.
struct Shot {
    clip: ClipId,
    item: ItemId,
    name: String,
    start: Tick,
    /// The source time of the shot's first frame, for its thumbnail.
    source: Tick,
    graded: bool,
}

/// What the page's controls asked for this frame.
#[derive(Default)]
struct Asked {
    /// `effects.setParam` payloads.
    params: Vec<Value>,
    /// Other commands, run after them.
    commands: Vec<(&'static str, Value)>,
}

/// A wheel or level bar being dragged: its changes merge into one undo step.
#[derive(Clone, Copy)]
struct WheelGesture;

fn copied_key() -> egui::Id {
    egui::Id::unique("hyprcut-grade-copied")
}

/// Draws the page in `body` when the Color tab is the one in use. False: the caller draws the dock.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, body: Rect) -> bool {
    if !crate::hyprcut_color::on(app) {
        return false;
    }
    let t = crate::hyprcut::tokens();
    ui.painter().rect_filled(body, 0.0, t.app_bg);
    follow_playhead(app);
    let shots = shots(app);
    let target = lumetri::selected(app);

    let bench_h = (body.height() * 0.36).clamp(250.0, 420.0);
    let top = Rect::from_min_max(body.min, pos2(body.max.x, body.max.y - bench_h - STRIP_H - 2.0 * GAP));
    let strip = Rect::from_min_size(pos2(body.min.x, top.max.y + GAP), vec2(body.width(), STRIP_H));
    let bench = Rect::from_min_max(pos2(body.min.x, strip.max.y + GAP), body.max);

    // top: the picture, and the scope (or every tool) beside it
    let side_w = (body.width() * 0.27).clamp(320.0, 560.0);
    let picture = Rect::from_min_max(top.min, pos2(top.max.x - side_w - GAP, top.max.y));
    let side = Rect::from_min_max(pos2(picture.max.x + GAP, top.min.y), top.max);
    tile(ui, &t, picture, None);
    panel(app, ui, PanelKind::Program, picture.shrink(1.0));
    let graded = target.as_ref().is_some_and(|(_, it)| it.effects.iter().any(|e| e.effect == EFFECT && e.enabled));
    crate::hyprcut_color_compare::show(app, ui, picture, graded);
    side_tile(app, ui, &t, side);

    let mut asked = Asked::default();
    tile(ui, &t, strip, None);
    strip_row(app, ui, &t, strip.shrink(8.0), &shots, target.as_ref().map(|(clip, _)| *clip), &mut asked);

    match &target {
        Some((clip, it)) => bench_row(app, ui, &t, bench, *clip, it, &mut asked),
        None => {
            tile(ui, &t, bench, None);
            let mut inner = child(ui, bench, "empty");
            craft::ui::contract::Show::show(crate::panels::empty_state(tl!("(no clip under the playhead)")), &mut inner);
        }
    }
    run(app, ui.ctx(), target.map(|(clip, _)| clip), asked);
    true
}

/// On this page the selection follows the playhead: when no selected video clip is under it, the
/// shot under it is selected, so the page, the stock panel and Effect Controls agree on the clip.
fn follow_playhead(app: &mut FilmcraftApp) {
    if app.playback.playing {
        return;
    }
    let Some(seq) = app.session.active_sequence() else { return };
    let at = app.session.playhead();
    let selected_here =
        app.session.state.selection.iter().any(|clip| seq.video_tracks.iter().any(|track| track.item(*clip).is_some_and(|it| it.start <= at && at < it.end())));
    if selected_here {
        return;
    }
    if let Some((clip, _)) = crate::hyprcut_color::under_playhead(app) {
        let _ = app.session.execute("timeline.select", json!({"clips": [clip.0]}));
    }
}

/// Every clip on a video track that is switched on, in film order.
fn shots(app: &FilmcraftApp) -> Vec<Shot> {
    let Some(seq) = app.session.active_sequence() else { return Vec::new() };
    let mut shots: Vec<Shot> = seq
        .video_tracks
        .iter()
        .filter(|track| track.enabled)
        .flat_map(|track| track.items.iter())
        .map(|it| Shot {
            clip: it.id,
            item: it.item,
            name: it.name.clone(),
            start: it.start,
            source: it.source_time_at(it.start),
            graded: it.effects.iter().any(|e| e.effect == EFFECT),
        })
        .collect();
    shots.sort_by_key(|shot| shot.start);
    shots
}

fn tile(ui: &egui::Ui, t: &Tokens, rect: Rect, title: Option<&str>) {
    ui.painter().rect_filled(rect, 4.0, t.panel_bg);
    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    if let Some(title) = title {
        ui.painter().text(pos2(rect.min.x + 12.0, rect.min.y + TITLE_H / 2.0 + 2.0), Align2::LEFT_CENTER, title, Tokens::ui(12.0), t.text_dim);
    }
}

fn child(ui: &mut egui::Ui, rect: Rect, salt: &str) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("hyprcut-color", salt)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

/// A stock panel, drawn in `rect` as the dock would.
fn panel(app: &mut FilmcraftApp, ui: &mut egui::Ui, kind: PanelKind, rect: Rect) {
    app.auto.add(&format!("panel.{}", kind.id()), rect, kind.title());
    let mut inner = child(ui, rect, &kind.id());
    crate::panels::show(app, &mut inner, kind, rect);
}

/// The one button of a tile that should be found without looking: an accent edge and full-strength text.
fn main_button(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, id: &str, label: &str) -> bool {
    let t = crate::hyprcut::tokens();
    let resp = crate::hyprcut_widgets::accessible_name(ui.interact(rect, egui::Id::unique(("hyprcut-color-main", id)), Sense::click()), label);
    app.auto.add(id, rect, label);
    ui.painter().rect_filled(rect, 4.0, if resp.hovered() { t.hover } else { t.control_surface });
    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.focus), StrokeKind::Outside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, Tokens::ui(13.0), t.text);
    resp.clicked()
}

/// A small text button. `on` draws it as the chosen one of a set.
fn chip(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, on: bool, enabled: bool) -> bool {
    let t = crate::hyprcut::tokens();
    let resp = ui.interact(rect, egui::Id::unique(("hyprcut-color-chip", id)), if enabled { Sense::click() } else { Sense::hover() });
    let resp = crate::hyprcut_widgets::accessible_name(resp, label);
    app.auto.add(id, rect, label);
    let fill = if on {
        t.pill_active_bg
    } else if enabled && resp.hovered() {
        t.hover
    } else {
        t.control_surface
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    if on {
        // the chosen one of a set: an edge as well as a fill, so it does not rest on colour alone
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.focus), StrokeKind::Outside);
    }
    let text = if !enabled {
        t.text_faint
    } else if on {
        t.text
    } else {
        t.text_dim
    };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, Tokens::ui(12.0), text);
    enabled && resp.clicked()
}

/// The tile beside the picture: the scope, or the tools of the stock Color Grading panel that the
/// bench does not hold (looks, HSL, vignette).
fn side_tile(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect) {
    tile(ui, t, rect, None);
    let key = egui::Id::unique("hyprcut-color-side");
    let mut tools: bool = ui.data(|d| d.get_temp(key)).unwrap_or(false);
    let mut x = rect.min.x + 8.0;
    for (id, label, is_tools) in [("color.side.scope", tl!("scope"), false), ("color.side.tools", tl!("more tools"), true)] {
        let w = label.chars().count() as f32 * 7.6 + 22.0;
        let r = Rect::from_min_size(pos2(x, rect.min.y + 6.0), vec2(w, 22.0));
        if chip(app, ui, r, id, label, tools == is_tools, true) {
            tools = is_tools;
        }
        x += w + 6.0;
    }
    ui.data_mut(|d| d.insert_temp(key, tools));
    let fix = Rect::from_min_size(pos2(rect.max.x - 150.0, rect.min.y + 5.0), vec2(142.0, 24.0));
    if main_button(app, ui, fix, "color.fixColors", tl!("fix the colours")) {
        let clip = lumetri::selected(app).map(|(clip, _)| clip);
        crate::hyprcut_colorfix::open(app, clip);
    }
    let inner = Rect::from_min_max(pos2(rect.min.x + 1.0, rect.min.y + 34.0), rect.max - vec2(1.0, 1.0));
    panel(app, ui, if tools { PanelKind::LumetriColor } else { PanelKind::LumetriScopes }, inner);
}

/// The shots, left to right, and the three things done to a whole grade.
fn strip_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect, shots: &[Shot], current: Option<ClipId>, asked: &mut Asked) {
    let buttons_w = 132.0;
    let list = Rect::from_min_max(rect.min, pos2(rect.max.x - buttons_w - 10.0, rect.max.y));
    let ctx = ui.ctx().clone();
    let copied: Option<ClipId> = ctx.data(|d| d.get_temp(copied_key()));
    let copied = copied.filter(|clip| shots.iter().any(|shot| shot.clip == *clip && shot.graded));

    // the strip moves to the current shot when it changes, and is his to scroll otherwise
    let seen_key = egui::Id::unique("hyprcut-color-strip-shot");
    let seen: Option<ClipId> = ctx.data(|d| d.get_temp(seen_key));
    let moved = seen != current;
    if let Some(clip) = current {
        ctx.data_mut(|d| d.insert_temp(seen_key, clip));
    }

    let th = list.height() - 12.0;
    let tw = (th * 16.0 / 9.0).round();
    let pitch = tw + 6.0;
    let mut inner = child(ui, list, "strip");
    egui::ScrollArea::horizontal().id_salt("hyprcut-color-strip").auto_shrink([false, false]).show_viewport(&mut inner, |ui, view| {
        let (area, _) = ui.allocate_exact_size(vec2((shots.len() as f32 * pitch).max(1.0), th), Sense::hover());
        let first = (view.min.x / pitch).floor().max(0.0) as usize;
        let last = ((view.max.x / pitch).ceil() as usize).min(shots.len());
        for (i, shot) in shots.iter().enumerate().take(last).skip(first) {
            let r = Rect::from_min_size(pos2(area.min.x + i as f32 * pitch, area.min.y), vec2(tw, th));
            let is_current = current == Some(shot.clip);
            let label = tlf!("Shot {number}: {name}", number = i + 1, name = shot.name);
            let resp =
                crate::hyprcut_widgets::accessible_name(ui.interact(r, egui::Id::unique(("hyprcut-color-shot", shot.clip.0)), Sense::click()), label.clone());
            app.auto.add(&format!("color.shot.{}", shot.clip.0), r, &label);
            let p = ui.painter();
            p.rect_filled(r, 3.0, t.control_well);
            if let Some((texture, _)) = app.thumbnail(&ctx, shot.item, shot.source, 160) {
                p.image(texture, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let edge = if is_current {
                Stroke::new(2.0, t.accent)
            } else if resp.hovered() || resp.has_focus() {
                Stroke::new(1.0, t.text_dim)
            } else {
                Stroke::new(1.0, t.separator)
            };
            p.rect_stroke(r, 3.0, edge, StrokeKind::Inside);
            // the shot's number, and a mark when it has a grade (a filled square, not colour alone)
            let badge = Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(26.0, 16.0));
            p.rect_filled(badge, 3.0, Color32::from_black_alpha(190));
            p.text(badge.center(), Align2::CENTER_CENTER, (i + 1).to_string(), Tokens::ui(10.0), Color32::WHITE);
            if shot.graded {
                let mark = Rect::from_center_size(pos2(r.max.x - 12.0, r.min.y + 12.0), vec2(10.0, 10.0));
                p.rect_filled(mark.expand(2.0), 3.0, Color32::from_black_alpha(190));
                p.rect_filled(mark, 2.0, t.accent);
            }
            if copied == Some(shot.clip) {
                let tag = Rect::from_min_size(pos2(r.min.x + 4.0, r.max.y - 20.0), vec2(52.0, 16.0));
                p.rect_filled(tag, 3.0, Color32::from_black_alpha(190));
                p.text(tag.center(), Align2::CENTER_CENTER, tl!("copied"), Tokens::ui(10.0), Color32::WHITE);
            }
            if resp.clicked() {
                asked.commands.push(("timeline.select", json!({"clips": [shot.clip.0]})));
                asked.commands.push(("playhead.set", json!({"time": shot.start.0})));
            }
        }
        if moved && let Some(i) = shots.iter().position(|shot| Some(shot.clip) == current) {
            ui.scroll_to_rect(Rect::from_min_size(pos2(area.min.x + i as f32 * pitch, area.min.y), vec2(tw, th)), Some(egui::Align::Center));
        }
    });

    let graded = current.is_some_and(|clip| shots.iter().any(|shot| shot.clip == clip && shot.graded));
    let x = rect.max.x - buttons_w;
    let h = ((rect.height() - 8.0) / 3.0).min(24.0);
    let row = |i: usize| Rect::from_min_size(pos2(x, rect.min.y + i as f32 * (h + 4.0)), vec2(buttons_w, h));
    if chip(app, ui, row(0), "color.grade.copy", tl!("copy grade"), false, graded)
        && let Some(clip) = current
    {
        ctx.data_mut(|d| d.insert_temp(copied_key(), clip));
    }
    let can_paste = copied.is_some() && current.is_some() && copied != current;
    if chip(app, ui, row(1), "color.grade.paste", tl!("paste grade"), false, can_paste)
        && let (Some(from), Some(to)) = (copied, current)
    {
        asked.commands.push(("hyprcut.grade.paste", json!({"from": from.0, "clips": [to.0]})));
    }
    if chip(app, ui, row(2), "color.grade.reset", tl!("reset shot"), false, graded)
        && let Some(clip) = current
    {
        asked.commands.push(("hyprcut.grade.reset", json!({"clips": [clip.0]})));
    }
}

/// The bench: balance and light, the wheels, the curve.
fn bench_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect, clip: ClipId, it: &TrackItem, asked: &mut Asked) {
    // a clip with no grade shows a neutral one; the first change adds the effect (`hyprcut_color`)
    let Some(idx) = it.effects.iter().position(|e| e.effect == EFFECT).or_else(|| crate::hyprcut_color::pending_index(it)) else { return };
    let Some(e) = it.effects.get(idx).cloned().or_else(crate::hyprcut_color::neutral) else { return };
    let at = app.session.playhead();
    let mt = it.effect_time_at(at.clamp(it.start, it.end() - Tick(1)));

    let w = rect.width() - 2.0 * GAP;
    let balance = Rect::from_min_size(rect.min, vec2((w * 0.27).round(), rect.height()));
    let curve_w = (w * 0.30).round();
    let curve = Rect::from_min_max(pos2(rect.max.x - curve_w, rect.min.y), rect.max);
    let wheels = Rect::from_min_max(pos2(balance.max.x + GAP, rect.min.y), pos2(curve.min.x - GAP, rect.max.y));

    tile(ui, t, balance, Some(tl!("balance and light")));
    let auto = Rect::from_min_size(pos2(balance.max.x - 142.0, balance.min.y + 3.0), vec2(134.0, 24.0));
    if main_button(app, ui, auto, "color.grade.autoBalance", tl!("auto balance")) {
        asked.commands.push(("hyprcut.grade.autoBalance", json!({"clip": clip.0})));
    }
    let mut inner = child(ui, Rect::from_min_max(balance.min + vec2(10.0, TITLE_H + 2.0), balance.max - vec2(10.0, 6.0)), "balance");
    egui::ScrollArea::vertical().id_salt("hyprcut-color-balance").auto_shrink([false, false]).show(&mut inner, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        lumetri::param_slider(ui, app, (&e, mt), "temperature", tl!("Temperature"), Some(Ramp::Temp), (clip, idx));
        lumetri::param_slider(ui, app, (&e, mt), "tint", tl!("Tint"), Some(Ramp::Tint), (clip, idx));
        lumetri::param_slider(ui, app, (&e, mt), "saturation", tl!("Saturation"), None, (clip, idx));
        ui.add_space(8.0);
        for (id, label) in [
            ("exposure", tl!("Exposure")),
            ("contrast", tl!("Contrast")),
            ("highlights", tl!("Highlights")),
            ("shadows", tl!("Shadows")),
            ("whites", tl!("Whites")),
            ("blacks", tl!("Blacks")),
        ] {
            lumetri::param_slider(ui, app, (&e, mt), id, label, None, (clip, idx));
        }
    });

    tile(ui, t, wheels, Some(tl!("wheels")));
    let area = Rect::from_min_max(wheels.min + vec2(10.0, TITLE_H), wheels.max - vec2(10.0, 8.0));
    let cell = area.width() / 3.0;
    // a wheel, with its name above and its level bar and value below
    let size = (cell - 24.0).min(area.height() - 64.0).max(60.0);
    for (i, (id, level, label)) in [
        ("wheel_shadows", "wheel_shadows_l", tl!("Shadows")),
        ("wheel_midtones", "wheel_midtones_l", tl!("Midtones")),
        ("wheel_highlights", "wheel_highlights_l", tl!("Highlights")),
    ]
    .into_iter()
    .enumerate()
    {
        let centre = pos2(area.min.x + cell * (i as f32 + 0.5), area.min.y + 22.0 + size / 2.0 + (area.height() - 64.0 - size).max(0.0) / 2.0);
        wheel(app, ui, t, &e, mt, centre, size, (id, level, label), clip, idx, &mut asked.params);
    }

    tile(ui, t, curve, Some(tl!("curve")));
    let chips_w = 84.0;
    let room = Rect::from_min_max(curve.min + vec2(10.0, TITLE_H + 2.0), curve.max - vec2(10.0 + chips_w + 8.0, 10.0));
    let side = room.width().min(room.height());
    let key = egui::Id::unique("hyprcut-color-curve-channel");
    let mut channel: usize = ui.data(|d| d.get_temp(key)).unwrap_or(0);
    let channels = [
        ("curve_luma", tl!("light"), Color32::WHITE),
        ("curve_red", tl!("red"), Color32::from_rgb(230, 70, 70)),
        ("curve_green", tl!("green"), Color32::from_rgb(80, 200, 90)),
        ("curve_blue", tl!("blue"), Color32::from_rgb(80, 130, 250)),
    ];
    for (i, (id, label, _)) in channels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(curve.max.x - 10.0 - chips_w, room.min.y + i as f32 * 28.0), vec2(chips_w, 24.0));
        if chip(app, ui, r, &format!("color.curve.{id}"), label, channel == i, true) {
            channel = i;
        }
    }
    ui.data_mut(|d| d.insert_temp(key, channel));
    let (id, label, _) = channels[channel.min(3)];
    let mut inner = child(ui, Rect::from_min_size(room.min, vec2(side, side)), "curve");
    lumetri::curve_graph(&mut inner, app, &e, (id, label, false), (clip, idx));
}

/// One colour wheel: drag the dot towards a colour, double-click to centre it. The bar under it is
/// the level of that range (darker to the left, brighter to the right), double-click for zero.
#[allow(clippy::too_many_arguments)]
fn wheel(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    t: &Tokens,
    e: &EffectInstance,
    mt: Tick,
    centre: Pos2,
    size: f32,
    (id, level_id, label): (&str, &str, &str),
    clip: ClipId,
    idx: usize,
    out: &mut Vec<Value>,
) {
    let set = |out: &mut Vec<Value>, param: &str, value: Value| out.push(json!({"clip": clip.0, "effect": idx, "param": param, "value": value}));
    let area = Rect::from_center_size(centre, vec2(size, size));
    let resp = ui.interact(area, egui::Id::unique(("hyprcut-color-wheel", id)), Sense::click_and_drag());
    let resp = crate::hyprcut_widgets::accessible_name(resp, label);
    app.auto.add(&format!("color.wheel.{id}"), area, label);
    let p = ui.painter();
    p.text(pos2(centre.x, area.min.y - 12.0), Align2::CENTER_CENTER, label, Tokens::ui(12.0), t.text_dim);
    let (outer, inner) = (size / 2.0, size / 2.0 - (size * 0.07).clamp(7.0, 12.0));
    let steps = 96;
    let mut mesh = egui::Mesh::default();
    for i in 0..steps {
        let a0 = i as f32 / steps as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / steps as f32 * std::f32::consts::TAU;
        let rgb = filmcraft_color::hsl_to_rgb(1.0 - (i as f32 / steps as f32), 0.75, 0.5);
        let colour = Color32::from_rgb((rgb[0] * 255.0) as u8, (rgb[1] * 255.0) as u8, (rgb[2] * 255.0) as u8);
        let base = mesh.vertices.len() as u32;
        for (a, r) in [(a0, inner), (a0, outer), (a1, outer), (a1, inner)] {
            mesh.colored_vertex(centre + vec2(a.cos(), -a.sin()) * r, colour);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    p.add(mesh);
    p.circle_filled(centre, inner - 1.0, t.control_well);
    p.line_segment([centre - vec2(inner - 8.0, 0.0), centre + vec2(inner - 8.0, 0.0)], Stroke::new(1.0, t.separator));
    p.line_segment([centre - vec2(0.0, inner - 8.0), centre + vec2(0.0, inner - 8.0)], Stroke::new(1.0, t.separator));
    let reach = inner - 8.0;
    let v = e.param(id).map(|param| param.vec2_at(mt)).unwrap_or_default();
    let dot = centre + vec2(v.x as f32, -v.y as f32) * reach;
    if dot.distance(centre) > 1.0 {
        p.line_segment([centre, dot], Stroke::new(1.0, t.text_dim));
    }
    p.circle_filled(dot, 6.0, t.text);
    p.circle_stroke(dot, 6.0, Stroke::new(2.0, t.panel_bg));
    if resp.has_focus() {
        p.circle_stroke(centre, outer + 2.0, Stroke::new(1.0, t.focus));
    }
    if resp.double_clicked() {
        set(out, id, json!([0.0, 0.0]));
    } else if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let d = (pos - centre) / reach;
        let d = if d.length() > 1.0 { d / d.length() } else { d };
        set(out, id, json!([d.x, -d.y]));
    }

    // the level bar
    let level = e.param(level_id).map(|param| param.f64_at(mt)).unwrap_or(0.0) as f32;
    let track = Rect::from_center_size(pos2(centre.x, area.max.y + 16.0), vec2(size, 4.0));
    let hit = ui.interact(track.expand2(vec2(6.0, 9.0)), egui::Id::unique(("hyprcut-color-level", level_id)), Sense::click_and_drag());
    let name = tlf!("{name} level", name = label);
    let hit = crate::hyprcut_widgets::accessible_name(hit, name.clone());
    app.auto.add(&format!("color.wheel.{level_id}"), hit.rect, &name);
    let p = ui.painter();
    p.rect_filled(track, 2.0, t.control_well);
    let knob = pos2(track.center().x + level / 100.0 * track.width() / 2.0, track.center().y);
    p.rect_filled(Rect::from_two_pos(pos2(track.center().x, track.min.y), pos2(knob.x, track.max.y)), 2.0, t.accent);
    p.circle_filled(knob, 6.0, t.text);
    p.circle_stroke(knob, 6.0, Stroke::new(2.0, t.panel_bg));
    if hit.has_focus() {
        p.rect_stroke(track.expand2(vec2(6.0, 9.0)), 3.0, Stroke::new(1.0, t.focus), StrokeKind::Inside);
    }
    let shown = format!("{level:+.0}");
    p.text(pos2(centre.x, track.max.y + 14.0), Align2::CENTER_CENTER, shown, Tokens::ui(11.0), if level.abs() < 0.5 { t.text_faint } else { t.hot_text });
    if hit.double_clicked() {
        set(out, level_id, json!(0.0));
    } else if (hit.dragged() || hit.clicked())
        && let Some(pos) = hit.interact_pointer_pos()
    {
        let value = ((pos.x - track.center().x) / (track.width() / 2.0) * 100.0).clamp(-100.0, 100.0);
        set(out, level_id, json!(value));
    }
}

/// Runs what the controls asked for. A drag is one undo step, as in the stock panel.
fn run(app: &mut FilmcraftApp, ctx: &egui::Context, target: Option<ClipId>, mut asked: Asked) {
    if let Some(clip) = target {
        crate::hyprcut_color::add_before_first_change(app, clip, &mut asked.params);
    }
    // a wheel drag is one undo step: its changes merge under one key per control
    let dragging = ctx.input(|i| i.pointer.any_down());
    for mut params in asked.params {
        if dragging && let Some(param) = params["param"].as_str() {
            let key = format!("hyprcut-wheel:{}:{param}", params["clip"]);
            let begin = ctx.data(|d| d.get_temp::<WheelGesture>(egui::Id::unique(&key))).is_none();
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(&key), WheelGesture));
            params["merge"] = json!(key);
            params["begin"] = json!(begin);
        }
        if let Err(error) = app.session.execute("effects.setParam", params) {
            app.ui.status = error.to_string();
        }
    }
    if !ctx.input(|i| i.pointer.any_down()) {
        ctx.data_mut(|d| d.remove_by_type::<WheelGesture>());
    }
    for (command, params) in asked.commands {
        match app.session.execute(command, params) {
            Ok(done) if command == "hyprcut.grade.autoBalance" => app.ui.status = balance_said(&done),
            Ok(_) => {}
            Err(error) => app.ui.status = error.to_string(),
        }
    }
}

/// What auto balance did, for the status bar.
fn balance_said(done: &Value) -> String {
    let n = |id: &str| done[id].as_f64().unwrap_or(0.0);
    let set = tlf!(
        "Auto balance: temperature {temperature}, tint {tint}, exposure {exposure}",
        temperature = format!("{:+.1}", n("temperature")),
        tint = format!("{:+.1}", n("tint")),
        exposure = format!("{:+.2}", n("exposure"))
    );
    if done["foundGrey"].as_bool().unwrap_or(true) {
        set
    } else if done["green"].as_bool().unwrap_or(false) {
        tlf!(
            "Auto balance: the bright part of this shot is grass or leaves, not white. Exposure set to {exposure}, colour left alone.",
            exposure = format!("{:+.2}", n("exposure"))
        )
    } else {
        // the partial answer is said, not passed off as a full one
        tlf!(
            "Auto balance: nothing white or grey in the shot to balance on. Exposure set to {exposure}, colour left alone.",
            exposure = format!("{:+.2}", n("exposure"))
        )
    }
}
