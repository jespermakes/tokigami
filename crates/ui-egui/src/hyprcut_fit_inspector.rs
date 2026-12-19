//! The fit inspector (Fit music wave 2, direction C; Jesper Makes fork, 16 Dec 2026).
//!
//! While fit mode is open, a narrow inspector takes the place of the panel in the top right column
//! (Effects in his layout, else Color Grading, Essential Sound, Properties or Effect Controls):
//! the picture and the timeline stay in full view, which is why it does not sit beside the lane or
//! float. When fit mode closes, the column shows its own panel again.
//!
//! Top to bottom: the track (name, source length, tempo); the length, big and typed, with a bar
//! more or less; Fit to (film end, marked range, the gap, markers by name, next cut, voice-over
//! end), each with the length it gives or greyed with the reason; the joint being worked on (where,
//! from and to, what it skips, its fade, a warning, Next best, Listen); the ending; the tempo; the
//! marks; the choices (3, each with what it plays and a strip of its pieces, keys 1 to 3);
//! Hear it and Done. While any of it is stand-in data, a line at the top says so.
//!
//! Hook: `panels.rs` ([`panel`], one line). Automation ids `fitInspector.*`.

use std::cell::Cell;

use egui::{Align2, Color32, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{ClipId, Sequence, TrackItem, TrackKind};
use serde_json::json;

use crate::FilmcraftApp;
use crate::dock::PanelKind;
use crate::hyprcut::Tokens;
use crate::hyprcut::{Palette, palette};
use crate::hyprcut_fit_data::{self as fd, Info};
use crate::hyprcut_fit_lane::{self as lane, t1};
use crate::hyprcut_music_fit::Target;
use crate::hyprcut_timeline::{Role, role_of, wash};

/// The panels whose place the inspector takes, first found wins. Never Program or Source.
const HOSTS: [PanelKind; 5] = [PanelKind::Effects, PanelKind::LumetriColor, PanelKind::EssentialSound, PanelKind::Properties, PanelKind::EffectControls];

thread_local! {
    static HOST: Cell<Option<PanelKind>> = const { Cell::new(None) };
}

/// Choose the column the inspector shows in and bring it forward (`hyprcut_fit_lane::open`).
pub fn show_host(app: &mut FilmcraftApp) {
    let host = HOSTS.into_iter().find(|k| app.ui.dock.contains(k));
    HOST.with(|h| h.set(host));
    match host {
        Some(k) => app.show_panel(k),
        None => app.ui.status = tl!("Fit mode is open on the timeline. Open Effects to see its inspector.").to_string(),
    }
}

/// Hook, `panels::show`: in fit mode the host panel's place shows the inspector. False leaves the
/// panel to draw itself.
pub fn panel(app: &mut FilmcraftApp, ui: &mut egui::Ui, kind: PanelKind, rect: Rect) -> bool {
    if !crate::hyprcut::enabled() || HOST.with(Cell::get) != Some(kind) {
        return false;
    }
    let Some(o) = lane::open_state() else { return false };
    let Some(it) = app.session.active_sequence().and_then(|q| q.find_item(o.clip)).map(|(_, it)| it.clone()) else { return false };
    let pal = palette();
    ui.painter().with_clip_rect(rect).rect_filled(rect, 0.0, pal.tile);
    let inner = rect.shrink2(vec2(16.0, 10.0));
    let foot = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 30.0), inner.max);
    let top = Rect::from_min_max(inner.min, pos2(inner.max.x, foot.min.y - 8.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(top).layout(egui::Layout::top_down(egui::Align::Min)).id_salt("hyprcut-fit-inspector"));
    egui::ScrollArea::vertical().id_salt("hyprcut-fit-inspector-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.set_width(top.width() - 10.0);
        body(app, ui, &it, &o, pal);
    });
    ui.painter().with_clip_rect(rect).rect_filled(
        Rect::from_min_max(pos2(rect.min.x, foot.min.y - 6.0), pos2(rect.max.x, foot.min.y - 5.0)),
        0.0,
        wash(pal.soft, 0.25),
    );
    let mut f =
        ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt("hyprcut-fit-inspector-foot"));
    footer(app, &mut f, &it, pal);
    true
}

fn heading(ui: &mut egui::Ui, pal: Palette, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text.to_uppercase()).font(Tokens::ui(10.5)).color(pal.soft).extra_letter_spacing(1.0));
    ui.add_space(3.0);
}

/// A plain button with its key on the right, named for the screen reader as "label, key".
fn keyed(ui: &mut egui::Ui, app: &mut FilmcraftApp, id: &str, label: &str, key: &str, why: Option<&str>) -> egui::Response {
    let b = ui.add_enabled(why.is_none(), egui::Button::new(label).shortcut_text(RichText::new(key).font(Tokens::ui(10.0))).min_size(vec2(0.0, 24.0)));
    let b = match why {
        Some(w) => b.on_disabled_hover_text(w),
        None => b,
    };
    let name = match why {
        Some(w) => format!("{label}, {key}: {w}"),
        None => format!("{label}, {key}"),
    };
    app.auto.add_response(id, &b, &name);
    b
}

/// A length to fit to, from the film.
struct Goal {
    key: &'static str,
    label: String,
    len: Result<f64, String>,
    /// The `hyprcut.music.fit` params with the engine's wave 2; `None` for the wave 1 targets.
    to: Option<serde_json::Value>,
    target: Option<Target>,
}

fn goals(seq: &Sequence, it: &TrackItem) -> Vec<Goal> {
    let start = it.start.seconds();
    let from = |end: Option<f64>, none: &str| match end {
        Some(e) if e > start + 0.05 => Ok(e - start),
        Some(_) => Err(tl!("It ends before this music starts").to_string()),
        None => Err(crate::i18n::t(none).to_string()),
    };
    let mut out = Vec::new();
    let video_end = seq.video_tracks.iter().flat_map(|t| t.items.iter()).map(|i| i.end().seconds()).reduce(f64::max);
    out.push(Goal {
        key: "videoEnd",
        label: tl!("film end").into(),
        len: from(video_end, "There is no picture in the film"),
        to: None,
        target: Some(Target::VideoEnd),
    });
    let range = match (seq.mark_in, seq.mark_out) {
        (Some(a), Some(b)) if b > a => Ok((b - a).seconds()),
        _ => Err(tl!("Mark an In and an Out first").to_string()),
    };
    out.push(Goal { key: "range", label: tl!("marked range").into(), len: range, to: None, target: Some(Target::Range) });
    let track = seq.find_item(it.id).and_then(|(t, _)| seq.track(t));
    let next = track.and_then(|t| t.items.iter().filter(|i| i.id != it.id && i.start >= it.start).map(|i| i.start.seconds()).reduce(f64::min));
    let tname = track.map(|t| t.name.clone()).unwrap_or_default();
    out.push(Goal {
        key: "gap",
        label: tlf!("gap on {track}", track = tname),
        len: from(next, "Nothing comes after this music on its track"),
        to: None,
        target: Some(Target::Gap),
    });
    let after: Vec<_> = seq.markers.iter().filter(|m| !m.name.is_empty() && m.start.seconds() > start + 0.5).collect();
    for m in after.iter().take(2) {
        out.push(Goal {
            key: "marker",
            label: m.name.clone(),
            len: Ok(m.start.seconds() - start),
            to: Some(json!({"to": "marker", "marker": m.name})),
            target: None,
        });
    }
    if after.is_empty() {
        out.push(Goal {
            key: "marker",
            label: tl!("a marker").into(),
            len: Err(tl!("No named marker after the music starts").to_string()),
            to: None,
            target: None,
        });
    }
    let end = it.end().seconds();
    let cut = lane::cuts(seq, end + 0.05, f64::MAX).first().copied();
    out.push(Goal {
        key: "nextCut",
        label: tl!("next cut").into(),
        len: from(cut, "No cut after the music ends"),
        to: Some(json!({"to": "nextCut"})),
        target: None,
    });
    let vo = seq
        .audio_tracks
        .iter()
        .filter(|t| role_of(TrackKind::Audio, &t.name) == Role::Voice)
        .flat_map(|t| t.items.iter())
        .map(|i| i.end().seconds())
        .reduce(f64::max);
    out.push(Goal {
        key: "voEnd",
        label: tl!("voice-over end").into(),
        len: from(vo, "There is no voice-over track"),
        to: Some(json!({"to": "voEnd"})),
        target: None,
    });
    out
}

fn fit_goal(app: &mut FilmcraftApp, it: &TrackItem, g: &Goal) {
    let Ok(len) = g.len else { return };
    match (g.target, &g.to) {
        (Some(t), _) => crate::hyprcut_music_fit::request(app, it.id, t),
        // the engine's own target, when it has it: it knows the room
        (None, Some(to)) => {
            let mut p = to.clone();
            p["clip"] = json!(it.id.0);
            if let Err(e) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit", p) {
                app.ui.status = tlf!("Fit music: {why}", why = e);
            }
        }
        _ => crate::hyprcut_music_fit::request(app, it.id, Target::Seconds(len)),
    }
}

/// Pick choice `n` (keys 1 to 3): fit again with it (the engine's wave 2). Choice 1 is the fit as
/// it is; the stand-in choices are shown, not applied.
pub fn pick_choice(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, n: usize) {
    if n >= info.choices.len() {
        return;
    }
    let p = json!({"clip": it.id.0, "to": "seconds", "seconds": it.duration.seconds(), "choice": n});
    if let Err(e) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit", p) {
        app.ui.status = tlf!("Fit music: {why}", why = e);
    }
}

fn draft_id(clip: ClipId) -> egui::Id {
    egui::Id::unique(("hyprcut-fit-inspector-length", clip.0))
}

fn body(app: &mut FilmcraftApp, ui: &mut egui::Ui, it: &TrackItem, o: &lane::Open, pal: Palette) {
    let (info, waiting) = lane::info(app, it);
    let Some(seq) = app.session.active_sequence().cloned() else { return };
    let busy = crate::hyprcut_music_fit::busy(it.id);
    let track = seq.find_item(it.id).and_then(|(t, _)| seq.track(t)).map(|t| t.name.clone()).unwrap_or_default();
    // ---- the track
    ui.horizontal(|ui| {
        ui.label(RichText::new(tlf!("fit music · {track}", track = track)).font(Tokens::ui(11.0)).color(pal.soft));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new("F").font(Tokens::ui(11.0)).color(pal.dim)));
    });
    let src_line = tlf!("{len} source · {bpm} BPM", len = t1(info.source.seconds), bpm = info.source.bpm.round());
    // a long file name is cut short (hover shows it whole), so nothing below runs off the panel
    ui.add(egui::Label::new(RichText::new(&it.name).font(Tokens::semibold(15.0)).color(pal.text)).truncate()).on_hover_text(&it.name);
    ui.label(RichText::new(src_line).font(Tokens::ui(11.5)).color(pal.soft));
    if info.stand_in || waiting {
        let long = tl!("preview data: bars, sections, ghosts and choices are estimates, the music could not be read");
        let (short, why) = if waiting { (tl!("Reading the music…"), tl!("Reading the music…")) } else { (tl!("preview data"), long) };
        let r = ui.label(RichText::new(format!("◌ {short}")).font(Tokens::ui(10.5)).color(pal.fx)).on_hover_text(why);
        app.auto.add_response("fitInspector.previewData", &r, why);
    }
    // ---- the length
    heading(ui, pal, tl!("length"));
    let field_id = draft_id(it.id);
    let typing = ui.ctx().memory(|m| m.has_focus(field_id.with("field")));
    let mut text: String = ui
        .data(|d| d.get_temp::<(i64, String)>(field_id))
        .filter(|(seen, _)| *seen == it.duration.0 || typing)
        .map(|(_, t)| t)
        .unwrap_or_else(|| t1(it.duration.seconds()));
    let parsed = crate::hyprcut_music_panel::parse_length(&text);
    let bar = info.source.bar_len();
    let mut fit_len: Option<f64> = None;
    egui::Frame::new().stroke(Stroke::new(1.5, if typing { pal.accent } else { wash(pal.soft, 0.5) })).inner_margin(egui::Margin::symmetric(10, 6)).show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 130.0).max(90.0);
                let field = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut text)
                        .id(field_id.with("field"))
                        .font(Tokens::mono(26.0))
                        .desired_width(w)
                        .frame(egui::Frame::NONE)
                        .text_color(pal.text),
                );
                app.auto.add_response("fitInspector.length", &field, tl!("Length"));
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    fit_len = parsed;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let why = busy.then_some(tl!("Fitting music…"));
                    if keyed(ui, app, "fitInspector.barShorter", tl!("- bar"), "-", why).clicked() {
                        fit_len = Some(it.duration.seconds() - bar);
                    }
                    if keyed(ui, app, "fitInspector.barLonger", tl!("+ bar"), "+", why).clicked() {
                        fit_len = Some(it.duration.seconds() + bar);
                    }
                });
            });
        },
    );
    ui.data_mut(|d| d.insert_temp(field_id, (it.duration.0, text.clone())));
    let joints = info.fit.as_ref().map_or(0, |f| f.joints.len());
    let got = if busy {
        tl!("Fitting music…").to_string()
    } else if info.fit.is_some() {
        tlf!("gets {len} · {n} joints", len = t1(it.duration.seconds()), n = joints)
    } else {
        tlf!("not fitted: plays as it is, {len}", len = t1(it.duration.seconds()))
    };
    let r = ui.label(RichText::new(&got).font(Tokens::ui(11.5)).color(pal.soft));
    app.auto.add_response("fitInspector.result", &r, &got);
    if ui.ctx().has_accesskit_node(r.id) {
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
    }
    if let Some(s) = fit_len.filter(|s| *s > 0.5) {
        crate::hyprcut_music_fit::request(app, it.id, Target::Seconds(s));
    }
    joint_section(app, ui, it, &info, o, pal, busy);
    // ---- fit to
    heading(ui, pal, tl!("fit to"));
    let gs = goals(&seq, it);
    let col = ((ui.available_width() - 8.0) / 2.0).max(120.0);
    let mut pick = None;
    egui::Grid::new("hyprcut-fit-goals").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        for (i, g) in gs.iter().enumerate() {
            let why = if busy { Some(tl!("Fitting music…").to_string()) } else { g.len.as_ref().err().cloned() };
            let len = g.len.as_ref().map(|l| t1(*l)).unwrap_or_default();
            let near = g.len.as_ref().is_ok_and(|l| (l - it.duration.seconds()).abs() < 0.15);
            let (rect, resp) = ui.allocate_exact_size(vec2(col, 26.0), if why.is_none() { Sense::click() } else { Sense::hover() });
            let p = ui.painter();
            let hovered = resp.hovered() && why.is_none();
            p.rect_filled(
                rect,
                0.0,
                if near {
                    wash(pal.accent, 0.16)
                } else if hovered {
                    pal.raise
                } else {
                    pal.well
                },
            );
            if near {
                p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, pal.accent);
            }
            if resp.has_focus() {
                p.rect_stroke(rect, 0.0, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
            }
            let tc = if why.is_none() { pal.text } else { pal.dim };
            p.text(pos2(rect.min.x + 10.0, rect.center().y), Align2::LEFT_CENTER, &g.label, Tokens::ui(11.5), tc);
            p.text(pos2(rect.max.x - 8.0, rect.center().y), Align2::RIGHT_CENTER, &len, Tokens::mono(11.5), tc);
            let name = match &why {
                Some(w) => format!("{}: {w}", g.label),
                None => format!("{} {len}", g.label),
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, why.is_none(), &name));
            let resp = match &why {
                Some(w) => resp.on_hover_text(w.as_str()),
                None => resp.on_hover_text(tlf!("Fit the music to {length}", length = len)),
            };
            app.auto.add_response(&format!("fitInspector.to.{}.{i}", g.key), &resp, &name);
            if resp.clicked() && why.is_none() {
                pick = Some(i);
            }
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
    if let Some(g) = pick.and_then(|i| gs.get(i)) {
        fit_goal(app, it, g);
    }
    let settings = lane::marks(&info, it.id);
    // ---- choices
    if !info.choices.is_empty() {
        heading(ui, pal, tl!("choices"));
        let current = settings.choice.min(info.choices.len().saturating_sub(1));
        let mut picked = None;
        for (i, c) in info.choices.iter().take(3).enumerate() {
            // what plays, wrapped in full, with the strip of its pieces under it
            let w = ui.available_width();
            let on = i == current;
            let desc = ui.painter().layout(c.description.clone(), Tokens::ui(11.5), if on { pal.text } else { pal.soft }, (w - 42.0).max(40.0));
            let h = 8.0 + desc.size().y + 6.0 + 10.0 + 8.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
            let p = ui.painter();
            p.rect_filled(
                rect,
                0.0,
                if on {
                    pal.raise
                } else if resp.hovered() {
                    pal.well
                } else {
                    Color32::TRANSPARENT
                },
            );
            if on {
                p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, pal.accent);
            }
            if resp.has_focus() {
                p.rect_stroke(rect, 0.0, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
            }
            let num = Rect::from_min_size(pos2(rect.min.x + 10.0, rect.min.y + 8.0), vec2(16.0, 16.0));
            p.rect_stroke(num, 0.0, Stroke::new(1.0, pal.soft), StrokeKind::Inside);
            p.text(num.center(), Align2::CENTER_CENTER, format!("{}", i + 1), Tokens::ui(10.5), pal.text);
            let gh = desc.size().y;
            p.galley(pos2(num.max.x + 10.0, rect.min.y + 8.0), desc, pal.text);
            let strip = Rect::from_min_max(pos2(num.max.x + 10.0, rect.min.y + 14.0 + gh), pos2(rect.max.x - 6.0, rect.min.y + 24.0 + gh));
            mini_strip(p, strip, &c.pieces, pal);
            let name = tlf!("Choice {n}: {what}", n = i + 1, what = c.description);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name));
            app.auto.add_response(&format!("fitInspector.choice.{i}"), &resp, &name);
            if resp.clicked() {
                picked = Some(i);
            }
        }
        if let Some(n) = picked {
            pick_choice(app, it, &info, n);
        }
    }
    // ---- ending and tempo
    heading(ui, pal, tl!("ending"));
    ui.horizontal(|ui| {
        for (e, label) in [(fd::Ending::Own, tl!("own ending")), (fd::Ending::Fade, tl!("downbeat + fade"))] {
            let r = ui.add(egui::RadioButton::new(settings.ending == e, label));
            app.auto.add_response(&format!("fitInspector.ending.{}", if e == fd::Ending::Own { "own" } else { "fade" }), &r, label);
            if r.clicked() {
                let p = json!({"clip": it.id.0, "to": "seconds", "seconds": it.duration.seconds(), "ending": if e == fd::Ending::Own { "own" } else { "fade" }, "fade": settings.fade});
                if let Err(err) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit", p) {
                    app.ui.status = err;
                }
            }
        }
    });
    heading(ui, pal, tl!("tempo"));
    ui.horizontal(|ui| {
        let bpm = info.source.bpm.round();
        for (t, label) in [(fd::Tempo::Half, "½".to_string()), (fd::Tempo::Normal, format!("{bpm}")), (fd::Tempo::Double, "×2".to_string())] {
            let r = ui.add(egui::Button::selectable(settings.tempo == t, label.as_str()).min_size(vec2(44.0, 24.0)));
            let name = match t {
                fd::Tempo::Half => tl!("half tempo").to_string(),
                fd::Tempo::Normal => tlf!("detected tempo, {bpm} BPM", bpm = bpm),
                fd::Tempo::Double => tl!("double tempo").to_string(),
            };
            app.auto.add_response(&format!("fitInspector.tempo.{}", t.key()), &r, &name);
            if r.clicked() {
                let p = json!({"clip": it.id.0, "to": "seconds", "seconds": it.duration.seconds(), "tempo": t.key()});
                if let Err(err) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit", p) {
                    app.ui.status = err;
                }
            }
        }
    });
    // ---- marks
    heading(ui, pal, tl!("marks"));
    if settings.keep.is_empty() && settings.skip.is_empty() && settings.hits.is_empty() {
        ui.label(RichText::new(tl!("Drag a stretch on the track's map, then K keep, X skip or H hit point.")).font(Tokens::ui(11.0)).color(pal.soft));
    }
    let mut drop: Option<(u8, usize)> = None;
    let rows: Vec<(u8, usize, String, String, Color32)> = settings
        .keep
        .iter()
        .enumerate()
        .map(|(i, (a, b))| (0u8, i, tl!("keep").to_string(), tlf!("{a} to {b}", a = t1(*a), b = t1(*b)), pal.voice))
        .chain(settings.skip.iter().enumerate().map(|(i, (a, b))| (1u8, i, tl!("skip").to_string(), tlf!("{a} to {b}", a = t1(*a), b = t1(*b)), pal.warn)))
        .chain(settings.hits.iter().enumerate().map(|(i, h)| {
            let on = seq
                .markers
                .iter()
                .find(|m| (m.start.seconds() - h.film).abs() < 0.2 && !m.name.is_empty())
                .map(|m| m.name.clone())
                .unwrap_or_else(|| t1(h.film - it.start.seconds()));
            (2u8, i, tl!("hit").to_string(), tlf!("{at} on {film}", at = t1(h.source), film = on), pal.fx)
        }))
        .collect();
    for (kind, i, word, what, c) in rows {
        ui.horizontal(|ui| {
            ui.add_sized([44.0, 18.0], egui::Label::new(RichText::new(&word).font(Tokens::semibold(11.5)).color(c)));
            ui.label(RichText::new(&what).font(Tokens::mono(11.5)).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.small_button("×");
                app.auto.add_response(&format!("fitInspector.mark.{word}.{i}.remove"), &r, &tlf!("Remove {word} {what}", word = word, what = what));
                if r.clicked() {
                    drop = Some((kind, i));
                }
            });
        });
    }
    if let Some((kind, i)) = drop {
        let mut s = settings.clone();
        match kind {
            0 if i < s.keep.len() => {
                s.keep.remove(i);
            }
            1 if i < s.skip.len() => {
                s.skip.remove(i);
            }
            2 if i < s.hits.len() => {
                s.hits.remove(i);
            }
            _ => {}
        }
        lane::apply_settings(app, it, s);
    }
    ui.add_space(12.0);
    ui.label(
        RichText::new(tl!("drag joint · alt off the beat · ←→ joint · shift ←→ a bar · tab next best · k keep · x skip · h hit · esc close"))
            .font(Tokens::ui(10.0))
            .color(pal.dim),
    );
}

/// The joint being worked on: where it jumps, how well it matches, its fade, Next best and Listen.
fn joint_section(app: &mut FilmcraftApp, ui: &mut egui::Ui, it: &TrackItem, info: &Info, o: &lane::Open, pal: Palette, busy: bool) {
    let joints = info.fit.as_ref().map_or(0, |f| f.joints.len());
    let joint = o.joint.and_then(|j| info.fit.as_ref().and_then(|f| f.joints.get(j)).cloned());
    if let Some(jt) = joint {
        heading(ui, pal, &tlf!("joint {n} · {at}", n = jt.index + 1, at = t1(jt.film - it.start.seconds())));
        ui.label(RichText::new(tlf!("{a} → {b} · skips {s}", a = t1(jt.from), b = t1(jt.to), s = t1(jt.skips()))).font(Tokens::mono(12.0)).color(pal.text));
        let mut how = Vec::new();
        if let Some(sc) = jt.score {
            how.push(tlf!("match {pct} %", pct = (sc * 100.0).round()));
        }
        if jt.pinned {
            how.push(tl!("moved by hand: a refit keeps it").to_string());
        }
        if !how.is_empty() {
            ui.label(RichText::new(how.join(" · ")).font(Tokens::ui(11.0)).color(pal.soft));
        }
        let fade_id = egui::Id::unique(("hyprcut-fit-fade", it.id.0, jt.index));
        let mut ms: f64 = ui.data(|d| d.get_temp(fade_id)).unwrap_or(jt.fade * 1000.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tl!("fade")).font(Tokens::ui(11.5)).color(pal.soft));
            let s = fade_slider(ui, &mut ms, !busy, pal);
            app.auto.add_response("fitInspector.joint.fade", &s, &tlf!("fade, {ms} ms", ms = ms.round()));
            if s.drag_stopped() || (s.changed() && !s.dragged()) {
                lane::joint_command(app, json!({"clip": it.id.0, "joint": jt.index, "fade": ms / 1000.0}));
                ui.data_mut(|d| d.remove::<f64>(fade_id));
            } else if s.dragged() {
                ui.data_mut(|d| d.insert_temp(fade_id, ms));
            }
        });
        if let Some(w) = &jt.warn {
            let r = ui.label(RichText::new(format!("⚠ {w}")).font(Tokens::ui(11.5)).color(pal.fx));
            app.auto.add_response("fitInspector.joint.warning", &r, w);
        }
        ui.horizontal(|ui| {
            if keyed(ui, app, "fitInspector.joint.nextBest", tl!("Next best"), "Tab", None).clicked() {
                lane::joint_command(app, json!({"clip": it.id.0, "joint": jt.index, "next": true}));
            }
            if keyed(ui, app, "fitInspector.joint.listen", tl!("▶ Listen"), "L", None).clicked() {
                lane::hear(app, ui.ctx(), jt.film - 2.0);
            }
        });
    } else if joints > 0 {
        heading(ui, pal, tl!("joint"));
        ui.label(RichText::new(tl!("Click a joint on the lane, or Left and Right to pick one.")).font(Tokens::ui(11.5)).color(pal.soft));
    }
}

/// The fade slider's range and step, milliseconds.
const FADE_MAX_MS: f64 = 1000.0;
const FADE_STEP_MS: f64 = 5.0;

/// A joint's fade, `ms` milliseconds: a rail with its filled part in the accent, a handle and the
/// value beside it. Drawn here from the theme's tokens, so every theme shows the rail (egui's
/// slider took its rail from the panel's own colour and showed a bare square in his theme). Drag
/// or click on the rail; with the focus, Left and Right step 5 ms, Shift 50 ms, Home and End go
/// to the ends. The response says `changed` on every change and `dragged` while held.
fn fade_slider(ui: &mut egui::Ui, ms: &mut f64, enabled: bool, pal: Palette) -> egui::Response {
    let w = (ui.available_width() - 64.0).clamp(80.0, 240.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 22.0), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let cy = rect.center().y;
    let rail = Rect::from_min_max(pos2(rect.min.x + 7.0, cy - 3.0), pos2(rect.max.x - 7.0, cy + 3.0));
    let before = *ms;
    if enabled {
        if (resp.dragged() || resp.clicked() || resp.drag_started())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let f = f64::from(((p.x - rail.min.x) / rail.width().max(1.0)).clamp(0.0, 1.0));
            *ms = (f * FADE_MAX_MS / FADE_STEP_MS).round() * FADE_STEP_MS;
            resp.request_focus();
        }
        if resp.has_focus() {
            let step = if ui.input(|i| i.modifiers.shift) { 10.0 * FADE_STEP_MS } else { FADE_STEP_MS };
            let (l, r, home, end) = ui.input(|i| {
                (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Home), i.key_pressed(egui::Key::End))
            });
            if l {
                *ms -= step;
            }
            if r {
                *ms += step;
            }
            if home {
                *ms = 0.0;
            }
            if end {
                *ms = FADE_MAX_MS;
            }
        }
    }
    *ms = ms.clamp(0.0, FADE_MAX_MS);
    if (*ms - before).abs() > 1e-9 {
        resp.mark_changed();
    }
    let p = ui.painter();
    let f = (*ms / FADE_MAX_MS) as f32;
    let x = rail.min.x + rail.width() * f;
    // the rail sunk into the panel with a rim, so it shows on any panel colour
    p.rect_filled(rail, 3.0, pal.well);
    p.rect_stroke(rail, 3.0, Stroke::new(1.0, wash(pal.soft, 0.7)), StrokeKind::Outside);
    let on = if enabled { pal.accent } else { pal.dim };
    p.rect_filled(Rect::from_min_max(rail.min, pos2(x, rail.max.y)), 3.0, on);
    let handle = Rect::from_center_size(pos2(x, cy), vec2(10.0, 18.0));
    p.rect_filled(handle, 2.0, if enabled { pal.text } else { pal.dim });
    p.rect_stroke(handle, 2.0, Stroke::new(1.0, pal.desk), StrokeKind::Inside);
    p.rect_filled(Rect::from_center_size(pos2(x, cy), vec2(2.0, 8.0)), 0.0, pal.desk);
    if resp.has_focus() {
        p.rect_stroke(handle.expand(2.0), 3.0, Stroke::new(1.5, pal.accent), StrokeKind::Outside);
    }
    let value = *ms;
    ui.label(RichText::new(tlf!("{ms} ms", ms = value.round())).font(Tokens::mono(11.5)).color(if enabled { pal.text } else { pal.dim }));
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, value, tl!("fade")));
    resp
}

/// Hear it and Done, pinned at the foot of the panel so they never scroll away.
fn footer(app: &mut FilmcraftApp, ui: &mut egui::Ui, it: &TrackItem, pal: Palette) {
    ui.horizontal(|ui| {
        let label = if app.playback.playing { tl!("■ Stop") } else { tl!("▶ Hear it") };
        if keyed(ui, app, "fitInspector.hearIt", label, "Space", None).clicked() {
            lane::hear(app, ui.ctx(), it.start.seconds());
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = ui.add(
                egui::Button::new(RichText::new(tl!("Done")).color(pal.desk))
                    .shortcut_text(RichText::new("Enter").color(pal.desk))
                    .fill(pal.accent)
                    .min_size(vec2(110.0, 26.0)),
            );
            app.auto.add_response("fitInspector.done", &b, tl!("Done, Enter"));
            if b.clicked() {
                lane::close(app);
            }
        });
    });
}

/// A strip of a choice's pieces: one block each, in its shade, numbered.
fn mini_strip(p: &egui::Painter, r: Rect, pieces: &[fd::Piece], pal: Palette) {
    let total: f64 = pieces.iter().map(|x| x.len).sum();
    if total <= 0.0 {
        return;
    }
    let mut x = r.min.x;
    for (i, pc) in pieces.iter().enumerate() {
        let w = (pc.len / total) as f32 * r.width();
        let b = Rect::from_min_max(pos2(x, r.min.y), pos2((x + w - 1.0).max(x + 1.0), r.max.y));
        p.rect_filled(b, 0.0, lane::shade(pal, i));
        if w > 12.0 {
            p.text(pos2(b.min.x + 3.0, b.center().y), Align2::LEFT_CENTER, format!("{}", i + 1), Tokens::ui(8.5), pal.desk);
        }
        x += w;
    }
}
