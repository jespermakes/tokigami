//! Hyprcut timeline look (Jesper Makes fork): direction D, step one. Clips, lanes and ruler.
//!
//! The design and its reasons: our design notes on the timeline design, 13 Dec 2026. In short: lanes are
//! sunk, a clip has a little thickness, sound has one colour per kind of track (camera sound,
//! voice, music) while picture stays neutral because it has frames, a cut is a visible seam, the
//! waveform fills the clip, the playhead carries its time, the marked range its length, and
//! chapter markers and script beats are named on the ruler.
//!
//! Everything here is flat rectangles and a few texts, all behind [`crate::hyprcut::enabled`], with
//! one-line hooks in the upstream timeline files. Every colour is a palette token or a mix of two.

use std::cell::{Cell, RefCell};

use egui::{Align2, Color32, Rect, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{MarkerKind, Sequence, Track, TrackItem, TrackKind};
use filmcraft_render::remix::{Remix, TickPiece};
use filmcraft_time::Tick;

use crate::hyprcut::Tokens;
use crate::hyprcut::{Palette, enabled, palette};

/// What a track is for. It decides the colour its clips carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Picture,
    ClipSound,
    Voice,
    Music,
    /// Sound effects and foley.
    Effects,
}

/// The track and the clip being drawn. The timeline draws on one thread, track by track and clip
/// by clip, so the hooks that take no track or clip read them from here.
#[derive(Clone, Copy)]
struct Now {
    role: Role,
    /// The track is muted (sound) or hidden (picture).
    quiet: bool,
    /// The clip is selected.
    lit: bool,
    /// The clip is switched on.
    on: bool,
    /// A colour the person gave this clip themself: it wins over the role colour.
    own: Option<Color32>,
    /// The colour the person gave the clip's track (`hyprcut.audioColor`): over its kind's.
    swatch: Option<crate::hyprcut_tl_scheme::Swatch>,
}

thread_local! {
    static NOW: Cell<Now> = const { Cell::new(Now { role: Role::Picture, quiet: false, lit: false, on: true, own: None, swatch: None }) };
    /// The clip being drawn, when its music is fitted: where its joints are (0 to 1 along it) and
    /// whether a fit is under way. Set by [`clip_strip`], drawn by [`edge`].
    static FIT: RefCell<Option<Fitted>> = const { RefCell::new(None) };
}

/// A fitted (or fitting) music clip, for the marks [`edge`] draws.
#[derive(Clone, Debug, Default, PartialEq)]
struct Fitted {
    joints: Vec<f32>,
    busy: bool,
    /// Where each piece starts along the clip (0 to 1) and the source second it plays from.
    starts: Vec<(f32, f64)>,
    /// The stretches of the track the pieces use, 0 to 1 along the track (for the thin map).
    used: Vec<(f32, f32)>,
    /// Hit points along the clip, 0 to 1.
    hits: Vec<f32>,
    /// While the edge is dragged: the length it would get (seconds), and why its pieces are only a
    /// sketch (`None`: the engine's plan, what the release stores).
    preview: Option<(f64, Option<String>)>,
}

/// Height of the name strip at the top of a clip (the stock name band).
const STRIP: f32 = 16.0;
/// Below this width a clip has no room for a strip, an edge or a foot: it is its colour only.
const NARROW: f32 = 9.0;
/// The dark foot under a clip: its thickness.
const FOOT: f32 = 2.0;
/// A chapter's name leaves this much of the marker row free under it, for the tips of the markers it covers.
const CHAPTER_GAP: f32 = 4.0;
/// How near the accent a role colour may sit before it swaps with the spare one (RGB distance).
const TOO_NEAR: f32 = 70.0;

pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub(crate) fn wash(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * alpha).round() as u8)
}

fn lum(c: Color32) -> f32 {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
}

fn dist(a: Color32, b: Color32) -> f32 {
    let d = |x: u8, y: u8| (f32::from(x) - f32::from(y)).powi(2);
    (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
}

/// A dark theme has light text. In a light one, shadows are made of the text colour.
fn dark(p: Palette) -> bool {
    lum(p.text) > lum(p.tile)
}

/// What a shadow is made of.
fn low(p: Palette) -> Color32 {
    if dark(p) { p.desk } else { p.text }
}

/// The colour of an empty lane.
fn lane(p: Palette) -> Color32 {
    p.well
}

/// What a track is for, from its kind and its name. A sound track with a name that says nothing
/// counts as camera sound.
pub fn role_of(kind: TrackKind, name: &str) -> Role {
    if kind == TrackKind::Video {
        return Role::Picture;
    }
    let n = name.to_lowercase();
    let word = |w: &str| n.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
    if ["music", "musik", "score"].iter().any(|w| n.contains(w)) {
        Role::Music
    } else if word("vo") || ["voice", "narrat", "speak", "tale"].iter().any(|w| n.contains(w)) {
        Role::Voice
    } else if word("sfx") || word("fx") || ["effect", "foley", "lydeffekt"].iter().any(|w| n.contains(w)) {
        Role::Effects
    } else {
        Role::ClipSound
    }
}

/// The colour of each role. In the Tokigami look, the timeline scheme's (`hyprcut_tl_scheme.rs`),
/// and the person's choice for a kind. Else picture has none of its own (it has frames): it takes
/// `soft`. Camera sound, voice and music take yellow, green and cyan, effects magenta; one that
/// sits too near the accent swaps with the theme's blue, so the playhead stays the only accent thing.
pub fn role_color(p: Palette, role: Role) -> Color32 {
    if role == Role::Picture
        && let Some((_, edge)) = crate::hyprcut_tl_scheme::picture()
    {
        return edge;
    }
    if let Some((_, edge)) = crate::hyprcut_tl_scheme::sound(role, None) {
        return edge;
    }
    let mut hues = [p.fx, p.voice, p.music];
    let mut spare = p.blue;
    for h in &mut hues {
        if dist(*h, p.accent) < TOO_NEAR && dist(spare, p.accent) >= TOO_NEAR {
            std::mem::swap(h, &mut spare);
        }
    }
    match role {
        Role::Picture => p.soft,
        Role::ClipSound => hues[0],
        Role::Voice => hues[1],
        Role::Music => hues[2],
        Role::Effects => p.title,
    }
}

/// The colour the clip being drawn carries: its own if the person gave it one, grey on a quiet
/// track, its role's otherwise.
fn hue(p: Palette, now: Now) -> Color32 {
    if now.quiet {
        return p.dim;
    }
    now.own.unwrap_or_else(|| match now.swatch.and_then(|w| crate::hyprcut_tl_scheme::sound(now.role, Some(w))) {
        Some((_, edge)) => edge,
        None => role_color(p, now.role),
    })
}

/// The clip body: `raise`, a touch lighter when selected, close to the lane when switched off,
/// half way to the lane on a quiet track.
fn body_color(p: Palette, now: Now, on: bool, lit: bool) -> Color32 {
    let scheme = if now.role == Role::Picture { crate::hyprcut_tl_scheme::picture() } else { crate::hyprcut_tl_scheme::sound(now.role, now.swatch) };
    let scheme = scheme.filter(|_| crate::hyprcut_look::tokigami());
    let base = match scheme {
        Some((body, _)) if on => {
            if lit {
                mix(body, p.text, 0.14)
            } else {
                body
            }
        }
        _ => crate::hyprcut::clip_body(p, on, lit),
    };
    if now.quiet && on { mix(base, lane(p), 0.5) } else { base }
}

// --- hooks ---------------------------------------------------------------------------------------

/// Hook, `timeline.rs`, at the top of each track's clips: remember which track is being drawn.
pub fn track(tr: &Track) {
    if !enabled() {
        return;
    }
    let quiet = if tr.kind == TrackKind::Audio { tr.muted } else { !tr.enabled };
    let swatch = if tr.kind == TrackKind::Audio { crate::hyprcut_tl_scheme::of_label(tr.label) } else { None };
    NOW.with(|n| n.set(Now { role: role_of(tr.kind, &tr.name), quiet, lit: false, on: true, own: None, swatch }));
}

/// The clip body colour (called by `hyprcut::clip_fill`).
pub fn body(clip_on: bool, lit: bool) -> Color32 {
    body_color(palette(), NOW.with(Cell::get), clip_on, lit)
}

/// Hook, `clips.rs`, right after the body is filled: the name strip, tinted with the clip's
/// colour, or in the text colour when the clip is selected. A clip too thin for a strip gets its
/// colour as a whole.
pub fn clip_strip(p: &egui::Painter, body: Rect, it: &TrackItem, selected: bool) {
    if !enabled() {
        return;
    }
    FIT.with(|f| *f.borrow_mut() = fitted(it));
    let pal = palette();
    let own = it.custom_label_color.map(|c| Color32::from_rgb(c.0[0], c.0[1], c.0[2]));
    let now = NOW.with(|n| {
        let now = Now { lit: selected, on: it.enabled, own, ..n.get() };
        n.set(now);
        now
    });
    if !it.enabled || body.width() < 1.0 {
        return;
    }
    let fill = body_color(pal, now, true, selected);
    let sound = now.role != Role::Picture;
    if body.width() < NARROW {
        if !sound {
            p.rect_filled(body, 0.0, mix(fill, hue(pal, now), 0.28));
        }
        return;
    }
    let strip = Rect::from_min_max(body.min, pos2(body.max.x, (body.min.y + STRIP).min(body.max.y)));
    // the panel writes the name on top in its own light ink, so a selected strip is a stronger tint, not the text colour
    let tokigami = crate::hyprcut_look::tokigami();
    let color = mix(
        fill,
        hue(pal, now),
        if tokigami {
            0.0 // Tokigami's clips are one colour, the edge carries the role (the mock-up)
        } else if selected {
            0.6
        } else if sound || own.is_some() {
            0.34
        } else {
            0.16
        },
    );
    p.rect_filled(strip, 0.0, color);
}

/// The clip's name: dark on the selected clip's light strip, quieter on a quiet track.
pub fn label(stock: Color32) -> Color32 {
    if !enabled() {
        return stock;
    }
    let (p, now) = (palette(), NOW.with(Cell::get));
    if now.lit && !crate::hyprcut_look::tokigami() {
        if dark(p) { p.desk } else { p.tile }
    } else if now.quiet {
        p.soft
    } else {
        p.text
    }
}

/// Hook, `clips.rs`: the name stays in view when its clip starts left of the view.
pub fn name_x(clip_left: f32, view_left: f32) -> f32 {
    if enabled() { clip_left.max(view_left) } else { clip_left }
}

/// The waveform in the clip's colour (called by `hyprcut::waveform_color`).
pub fn wave(stock: Color32) -> Color32 {
    if !enabled() {
        return stock;
    }
    let (p, now) = (palette(), NOW.with(Cell::get));
    if now.on { wash(hue(p, now), 0.75) } else { wash(p.dim, 0.5) }
}

/// Hook, `waveforms.rs`: the waveform fills the clip under its name strip (stock: the lower 42 %).
pub fn wave_zone(stock: f32, body_height: f32) -> f32 {
    if enabled() && body_height >= 50.0 { (body_height - STRIP - FOOT - 1.0).max(stock) } else { stock }
}

/// Hook, `timeline_volume.rs`: the volume line is quieter than the waveform it lies on.
pub fn volume_line(stock: Color32) -> Color32 {
    if enabled() { wash(palette().soft, 0.7) } else { stock }
}

/// Hook, `timeline_volume.rs`: the line's shadow, which is black in stock and a scar in a light theme.
pub fn volume_shadow(stock: Color32) -> Color32 {
    if enabled() { wash(lane(palette()), 0.6) } else { stock }
}

/// What is painted last on a clip (called by `hyprcut::clip_edge`): the foot, the seam at its
/// end, the 3 px edge in its colour and, on a switched-off clip, an outline.
pub fn edge(p: &egui::Painter, body: Rect) {
    let (pal, now) = (palette(), NOW.with(Cell::get));
    let w = body.width();
    if w < 1.0 {
        return;
    }
    let seam = Rect::from_min_max(pos2(body.max.x - 1.0, body.min.y), body.max);
    if w < NARROW {
        // the stock black line at a clip's start becomes a seam in the lane's colour
        let start = Rect::from_min_max(body.min, pos2(body.min.x + 1.0, body.max.y));
        if w >= 2.0 {
            p.rect_filled(start, 0.0, lane(pal));
        } else {
            // a clip one pixel wide is all line: give it back its body
            let fill = body_color(pal, now, now.on, now.lit);
            p.rect_filled(start, 0.0, if now.role == Role::Picture && now.on { mix(fill, hue(pal, now), 0.28) } else { fill });
        }
        return;
    }
    let fill = body_color(pal, now, now.on, now.lit);
    if now.on && body.height() > 24.0 {
        let foot = Rect::from_min_max(pos2(body.min.x, body.max.y - FOOT), body.max);
        p.rect_filled(foot, 0.0, mix(fill, low(pal), if dark(pal) { 0.55 } else { 0.30 }));
    }
    p.rect_filled(seam, 0.0, lane(pal));
    let color = hue(pal, now);
    let edge = Rect::from_min_max(body.min, pos2(body.min.x + crate::hyprcut::CLIP_EDGE, body.max.y));
    p.rect_filled(edge, 0.0, if now.on { color } else { wash(color, 0.45) });
    if !now.on {
        p.rect_stroke(Rect::from_min_max(body.min, pos2(body.max.x - 1.0, body.max.y)), 0.0, Stroke::new(1.0, pal.dim), StrokeKind::Inside);
    }
    crate::hyprcut_look::clip_fold(p, body, fill);
    if now.lit && now.on {
        crate::hyprcut_look::selected_outline(p, body);
    }
    if let Some(f) = FIT.with(|f| f.borrow_mut().take()) {
        joints(p, body, pal, &f);
    }
}

/// Hook, `panels/timeline/clips.rs`, first in the clip's content: the body in look D's colour over
/// the fill the panel gave it, and the name strip. The panel draws the name over it afterwards.
pub fn face(app: &crate::FilmcraftApp, p: &egui::Painter, tr: &Track, it: &TrackItem, body: Rect) {
    if !enabled() {
        return;
    }
    track(tr);
    let selected = app.session.state.selection.contains(&it.id);
    let now = NOW.with(Cell::get);
    p.rect_filled(body, 0.0, body_color(palette(), now, it.enabled, selected));
    clip_strip(p, body, it, selected);
}

/// Hook, `panels/timeline/clips.rs`, last in the clip's content: the foot, the seam and the edge.
pub fn face_end(p: &egui::Painter, body: Rect) {
    if enabled() {
        edge(p, body);
    }
}

/// Hook, `panels/timeline.rs`, after the panel has shown: what look D draws on top of it, from the
/// layout the panel reported this pass. The marked range over the clips and its band on the
/// ruler, the chapter lines and names, the range's length, the playhead's time, and fit mode's lane.
pub fn over(app: &mut crate::FilmcraftApp, ui: &mut egui::Ui, rect: Rect, seq: &Sequence) {
    if !enabled() {
        return;
    }
    let Some(layout) = crate::hyprcut_tl_layout::Layout::of(app, rect) else { return };
    let painter = ui.painter_at(rect);
    crate::hyprcut_tl_scheme::header_column(&painter, rect, layout.content.min.x);
    let rate = seq.settings.frame_rate;
    let x_of = |t: Tick| layout.x_of(t);
    let (mark_in, mark_out) = (seq.mark_in.map(x_of), seq.mark_out.map(|o| x_of(o + rate.frame_duration())));
    crate::hyprcut::range_over_clips(&painter, layout.content, mark_in, mark_out, x_of(seq.duration()));
    if mark_in.is_some() || mark_out.is_some() {
        let (a, b) = (mark_in.unwrap_or(layout.ruler.min.x).max(layout.ruler.min.x), mark_out.unwrap_or(x_of(seq.duration())).min(layout.ruler.max.x));
        if b > a {
            let band = Rect::from_min_max(pos2(a, layout.ruler.max.y - 6.0), pos2(b, layout.ruler.max.y));
            crate::hyprcut::range_band(&painter.with_clip_rect(layout.ruler), band);
        }
    }
    chapters_over_clips(&painter, layout.content, seq, &x_of);
    let timecode = |d: Tick| filmcraft_time::format_time(d, rate, seq.settings.drop_frame, seq.settings.display, 48000);
    ruler(&painter.with_clip_rect(layout.ruler), layout.ruler, seq, &x_of, &timecode);
    let ph = app.shown_playhead();
    let px = x_of(ph);
    if px >= layout.content.min.x && px <= layout.content.max.x {
        playhead(&painter, px, layout.ruler, layout.content, &timecode(ph));
    }
    crate::hyprcut_fit_lane::draw(app, ui, &painter, seq, &layout);
    crate::hyprcut_fit_lane::interact(app, ui, seq, &layout);
    crate::hyprcut_note_box::over(app, ui, seq, &layout);
    crate::hyprcut_alt_takes::over(app, ui, seq, &layout); // AG-13: the mark on clips with alternative takes
    crate::hyprcut_agent::ghost::over(app, ui, seq, &layout); // AG-06: the agent's proposal as ghosts
}

/// Hook, `panels/timeline.rs`, before the panel shows: fit mode's frame (the live fit of an edge
/// drag, the lane's reveal) and the wheel zoom, both from the layout of the last pass.
pub fn before(app: &mut crate::FilmcraftApp, ui: &egui::Ui, rect: Rect, seq: &Sequence) {
    let layout = if enabled() { crate::hyprcut_tl_layout::Layout::of(app, rect) } else { None };
    if let Some(l) = &layout {
        crate::hyprcut_fit_lane::frame(app, seq, l);
    }
    crate::hyprcut_tl_zoom::apply(app, ui.ctx(), ui.layer_id(), seq, layout.as_ref());
}

// --- fitted music (our design notes on music fit, 16 Dec 2026) -----------------------------------------

/// The pieces a fitted clip plays, each from the clip's start: (where it starts on the clip, the
/// piece). `None` when the clip is not fitted. While its edge is dragged, the live fit's pieces.
fn pieces(it: &TrackItem) -> Option<Vec<(Tick, TickPiece)>> {
    if enabled()
        && let Some(p) = crate::hyprcut_fit_lane::edge_preview(it.id)
    {
        return Some(p.pieces);
    }
    if !filmcraft_render::remix::is_remixed(it) {
        return None;
    }
    let rm = Remix::of(it).filter(|r| !r.is_empty())?;
    let mut at = Tick::ZERO;
    Some(
        rm.pieces
            .iter()
            .map(|p| {
                let here = at;
                at += p.len;
                (here, *p)
            })
            .collect(),
    )
}

/// The pieces a fitted clip plays (or the live fit while its edge is dragged), for its waveform
/// (`hyprcut_fit_wave::closed`). `None` for a clip that is not fitted.
pub(crate) fn fitted_pieces(it: &TrackItem) -> Option<Vec<(Tick, TickPiece)>> {
    pieces(it)
}

/// Whether the clip being drawn shows its waveform in the shades of its pieces: switched on and
/// on a track that is not muted. Otherwise in the stock waveform colour, which says it is quiet.
pub(crate) fn fitted_wave_in_shades() -> bool {
    let now = NOW.with(Cell::get);
    now.on && !now.quiet
}

/// The joints of `it` (0 to 1 along the clip) and whether a fit is under way; `None` for a clip
/// that is neither fitted nor fitting.
fn fitted(it: &TrackItem) -> Option<Fitted> {
    let busy = crate::hyprcut_music_fit::busy(it.id);
    let preview = if enabled() { crate::hyprcut_fit_lane::edge_preview(it.id).map(|p| (p.length.seconds(), p.sketch)) } else { None };
    if !(busy || preview.is_some() || filmcraft_render::remix::is_remixed(it)) {
        return None;
    }
    let ps = pieces(it).unwrap_or_default();
    let dur = it.duration.0.max(1) as f64;
    let along = |t: Tick| (t.0 as f64 / dur) as f32;
    let joints: Vec<f32> = ps.iter().skip(1).map(|(at, _)| along(*at)).filter(|x| *x > 0.0 && *x < 1.0).collect();
    let starts = ps.iter().map(|(at, p)| (along(*at), p.src.seconds())).collect();
    // the track: the span the analysis covers, as far as any piece reaches
    let s0 = it.source_in.seconds();
    let original = Remix::of(it).map_or(it.duration, |r| r.original).seconds();
    let s1 = ps.iter().map(|(_, p)| (p.src + p.len).seconds()).fold(s0 + original, f64::max);
    let span = (s1 - s0).max(1e-6);
    let used = ps.iter().map(|(_, p)| (((p.src.seconds() - s0) / span) as f32, (((p.src + p.len).seconds() - s0) / span) as f32)).collect();
    let hits = crate::hyprcut_fit_lane::cached_hits(it.id)
        .iter()
        .map(|f| ((f - it.start.seconds()) / it.duration.seconds().max(1e-6)) as f32)
        .filter(|x| (0.0..=1.0).contains(x))
        .collect();
    Some(Fitted { joints, busy, starts, used, hits, preview })
}

/// How a clip's waveform finds its media: through the pieces of a fitted clip, so each piece shows
/// its own slice of the track, and straight through the source otherwise (stock). Built once per
/// clip drawn.
pub struct WaveMap(Option<Vec<(Tick, TickPiece)>>);

/// Hook, `waveforms.rs`: the map for `it`. Stock (straight) with the skin off.
pub fn wave_map(it: &TrackItem) -> WaveMap {
    WaveMap(if enabled() { pieces(it) } else { None })
}

impl WaveMap {
    /// Media time `it` plays at timeline time `t`. Past the plan's end (while the edge is being
    /// dragged) the last piece runs on.
    pub fn source_at(&self, it: &TrackItem, t: Tick) -> Tick {
        let Some(ps) = self.0.as_ref().filter(|p| !p.is_empty()) else { return it.source_time_at(t) };
        let rel = (t - it.start).max(Tick::ZERO);
        let i = ps.partition_point(|(at, _)| *at <= rel).saturating_sub(1);
        let (at, p) = ps[i];
        p.src + (rel - at)
    }
}

/// Height of the thin map of the track under a fitted clip's name.
const MAP_H: f32 = 6.0;

/// The marks on a fitted clip (direction C, closed): under the name a thin map of the whole track
/// with the stretches the pieces use; at each joint a notch in the strip and a light line with a
/// dark rim (a shape, so the joint does not hang on colour); each piece says where it is from when
/// there is room; hit points as pins at the foot; "fitted" on the strip. While the edge is dragged,
/// the length it would get, in the accent.
fn joints(p: &egui::Painter, body: Rect, pal: Palette, f: &Fitted) {
    if body.width() < NARROW {
        return;
    }
    let top = (body.min.y + STRIP).min(body.max.y);
    let line = wash(pal.text, 0.9);
    let rim = wash(low(pal), 0.8);
    let tall = body.height() > 34.0;
    // the thin map
    if tall && body.width() > 40.0 {
        let map = Rect::from_min_max(pos2(body.min.x + crate::hyprcut::CLIP_EDGE, top), pos2(body.max.x - 1.0, top + MAP_H));
        p.rect_filled(map, 0.0, mix(role_color(pal, Role::Music), low(pal), 0.55));
        for (i, (a, b)) in f.used.iter().enumerate() {
            let (xa, xb) = (map.min.x + map.width() * a.clamp(0.0, 1.0), map.min.x + map.width() * b.clamp(0.0, 1.0));
            p.rect_filled(Rect::from_min_max(pos2(xa, map.min.y + 1.0), pos2(xb.max(xa + 1.0), map.max.y - 1.0)), 0.0, crate::hyprcut_fit_lane::shade(pal, i));
        }
    }
    let below = if tall { top + MAP_H } else { top };
    for j in &f.joints {
        let x = (body.min.x + body.width() * j).round();
        p.rect_filled(Rect::from_min_max(pos2(x - 2.0, below), pos2(x + 2.0, body.max.y - FOOT)), 0.0, rim);
        p.rect_filled(Rect::from_min_max(pos2(x - 1.0, below), pos2(x + 1.0, body.max.y - FOOT)), 0.0, line);
        let notch = vec![pos2(x - 4.0, top - 5.0), pos2(x + 4.0, top - 5.0), pos2(x, top)];
        p.add(egui::Shape::convex_polygon(notch, line, Stroke::new(1.0, rim)));
    }
    // where each piece is from
    if tall {
        let font = Tokens::ui(10.0);
        for (i, (a, src)) in f.starts.iter().enumerate() {
            let next = f.starts.get(i + 1).map_or(1.0, |n| n.0);
            let (xa, xb) = (body.min.x + body.width() * a, body.min.x + body.width() * next);
            let text = tlf!("{n} from {at}", n = i + 1, at = crate::hyprcut_fit_lane::t1(*src));
            let g = p.layout_no_wrap(text, font.clone(), pal.text);
            if xb - xa > g.size().x + 14.0 {
                let at = pos2(xa.max(p.clip_rect().min.x) + 6.0, below + 3.0);
                p.rect_filled(Rect::from_min_size(at - vec2(2.0, 0.0), g.size() + vec2(4.0, 1.0)), 0.0, wash(low(pal), 0.55));
                p.galley(at, g, pal.text);
            }
        }
    }
    // hit points: a pin standing on the foot
    for h in &f.hits {
        let x = body.min.x + body.width() * h;
        let foot = body.max.y - FOOT;
        p.add(egui::Shape::convex_polygon(vec![pos2(x - 4.0, foot), pos2(x + 4.0, foot), pos2(x, foot - 7.0)], pal.fx, Stroke::new(1.0, rim)));
    }
    if let Some((len, sketch)) = &f.preview {
        // the engine's plan for this length is what the release stores: the tag counts its
        // joints. A sketch (the music is still being read, or the length will not fit) says so,
        // on a quieter tag, and promises nothing.
        let len = crate::hyprcut_fit_lane::t1(*len);
        let text = match sketch {
            None => match f.joints.len() {
                1 => tlf!("{len} · 1 joint · let go to fit", len = len),
                n => tlf!("{len} · {n} joints · let go to fit", len = len, n = n),
            },
            Some(why) => tlf!("{len} · {why}", len = len, why = why),
        };
        let (fill, ink) = if sketch.is_none() { (pal.accent, pal.desk) } else { (pal.text, pal.desk) };
        let g = p.layout_no_wrap(text, Tokens::semibold(10.5), ink);
        let r = Rect::from_min_size(pos2(body.max.x - g.size().x - 14.0, body.min.y + 1.0), vec2(g.size().x + 10.0, STRIP - 2.0));
        let r = r.translate(vec2((p.clip_rect().max.x - 4.0 - r.max.x).min(0.0), 0.0));
        p.rect_filled(r, 0.0, fill);
        if sketch.is_some() {
            p.rect_stroke(r, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
        }
        p.galley(pos2(r.min.x + 5.0, r.center().y - g.size().y / 2.0), g, ink);
        return;
    }
    let tag = if f.busy { crate::i18n::t("Fitting music…") } else { crate::i18n::t("fitted") };
    let font = Tokens::ui(10.0);
    let g = p.layout_no_wrap(tag.to_string(), font, pal.text);
    let w = g.size().x + 8.0;
    // room for the name on the left and the fx badge on the right
    if body.width() > w + 90.0 {
        let r = Rect::from_min_size(pos2(body.max.x - 26.0 - w, body.min.y + 2.0), vec2(w, (STRIP - 4.0).max(8.0)));
        p.rect_filled(r, 3.0, wash(low(pal), 0.55));
        p.rect_stroke(r, 3.0, Stroke::new(1.0, wash(pal.text, 0.5)), StrokeKind::Inside);
        p.galley(pos2(r.min.x + 4.0, r.center().y - g.size().y / 2.0), g, pal.text);
    }
}

/// Hook, `state.rs`: a picture clip shows its first and its last frame (stock: the first only).
pub fn thumbnails(stock: craft::timeline::ui::ThumbnailMode) -> craft::timeline::ui::ThumbnailMode {
    if enabled() { craft::timeline::ui::ThumbnailMode::HeadAndTail } else { stock }
}

/// A length as short timecode: leading zero groups dropped, down to minutes and seconds
/// (`00:00:13:20` is `13:20`).
fn short_time(full: &str) -> &str {
    let mut s = full;
    while s.matches([':', ';']).count() > 1 {
        match s.strip_prefix("00:").or_else(|| s.strip_prefix("00;")) {
            Some(rest) => s = rest,
            None => break,
        }
    }
    s
}

/// Chapters and the script's beats (`hyprcut.script.beats`) carry their name on the ruler and a line
/// down the tracks: both are the film's shape, what you cut to.
fn named_on_ruler(m: &filmcraft_project::Marker) -> bool {
    m.kind == MarkerKind::Chapter || filmcraft_engine::hyprcut_script::is_beat(m)
}

/// Hook, `ruler.rs`, after the markers: chapter markers get their name on the marker row (the
/// tips of the markers under a name still show below it), and the
/// marked range its length. `x_of` is the layout's; `timecode` writes a length the way the ruler does.
pub fn ruler(p: &egui::Painter, ruler: Rect, seq: &Sequence, x_of: &dyn Fn(Tick) -> f32, timecode: &dyn Fn(Tick) -> String) {
    if !enabled() {
        return;
    }
    let pal = palette();
    let row = Rect::from_min_max(pos2(ruler.min.x, ruler.min.y + 1.0), pos2(ruler.max.x, ruler.min.y + 15.0));
    let font = Tokens::ui(10.0);
    let cw = p.ctx().fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
    let chapters: Vec<(f32, &str)> = seq.markers.iter().filter(|m| named_on_ruler(m)).map(|m| (x_of(m.start), m.name.as_str())).collect();
    for (i, (x, name)) in chapters.iter().enumerate() {
        let next = chapters.get(i + 1).map_or(ruler.max.x, |c| c.0);
        if next < ruler.min.x || *x > ruler.max.x {
            continue;
        }
        let room = ((next - x - 12.0) / cw).floor().max(0.0) as usize;
        let n = name.chars().count();
        let shown: String = if n <= room { (*name).to_owned() } else { name.chars().take(room.saturating_sub(1)).chain(std::iter::once('…')).collect() };
        let width = if room < 3 { 3.0 } else { shown.chars().count() as f32 * cw + 12.0 };
        let flag = Rect::from_min_max(pos2(*x, row.min.y - 1.0), pos2(x + width, row.max.y - CHAPTER_GAP));
        p.rect_filled(flag, 0.0, pal.raise);
        p.rect_filled(Rect::from_min_max(flag.min, pos2(x + 3.0, flag.max.y)), 0.0, pal.soft);
        if room >= 3 {
            p.text(pos2(x + 8.0, flag.center().y), Align2::LEFT_CENTER, crate::hyprcut_names::shown(&shown), font.clone(), pal.text);
        }
    }
    if let (Some(start), Some(out)) = (seq.mark_in, seq.mark_out) {
        let end = out + seq.settings.frame_rate.frame_duration();
        let (a, b, text) = (x_of(start), x_of(end), timecode(end - start));
        let text = short_time(&text);
        let width = text.chars().count() as f32 * cw + 12.0;
        if b - a > width + 8.0 {
            let tag = Rect::from_min_max(pos2(a, row.min.y), pos2(a + width, row.max.y));
            p.rect_filled(tag, 0.0, crate::hyprcut_tl_scheme::range_edge());
            p.text(tag.center(), Align2::CENTER_CENTER, text, Tokens::semibold(10.5), if dark(pal) { pal.desk } else { pal.tile });
        }
    }
}

/// Hook, `timeline.rs`, after the range over the clips: a faint line down the tracks at each
/// chapter, so the film has a shape when it is all on screen.
pub fn chapters_over_clips(p: &egui::Painter, tracks: Rect, seq: &Sequence, x_of: &dyn Fn(Tick) -> f32) {
    if !enabled() {
        return;
    }
    let color = wash(palette().soft, 0.3);
    let p = p.with_clip_rect(tracks.intersect(p.clip_rect()));
    for m in seq.markers.iter().filter(|m| named_on_ruler(m)) {
        let x = x_of(m.start);
        if x >= tracks.min.x && x <= tracks.max.x {
            p.rect_filled(Rect::from_min_max(pos2(x, tracks.min.y), pos2(x + 1.0, tracks.max.y)), 0.0, color);
        }
    }
}

/// Hook, `timeline.rs`, after the stock playhead: a 2 px line with a dark halo, so it reads inside
/// the marked range (which is the same accent), and its time on a flag in the ruler.
pub fn playhead(p: &egui::Painter, x: f32, ruler: Rect, tracks: Rect, time: &str) {
    if !enabled() {
        return;
    }
    let pal = palette();
    let on_accent = if dark(pal) { pal.desk } else { pal.tile };
    let font = Tokens::semibold(10.5);
    let time = short_time(time);
    let cw = p.ctx().fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
    let half = (time.chars().count() as f32 * cw + 10.0) / 2.0;
    let cx = x.clamp(tracks.min.x + half, (tracks.max.x - half).max(tracks.min.x + half));
    let flag = Rect::from_center_size(pos2(cx, ruler.max.y - 8.0), vec2(half * 2.0, 15.0));
    if !crate::hyprcut_look::playhead_crease(p, x, ruler.max.y, tracks.max.y, flag) {
        p.rect_filled(Rect::from_min_max(pos2(x - 2.0, ruler.max.y), pos2(x + 2.0, tracks.max.y)), 0.0, wash(pal.desk, 0.7));
        p.rect_filled(Rect::from_min_max(pos2(x - 1.0, ruler.max.y), pos2(x + 1.0, tracks.max.y)), 0.0, pal.accent);
        p.rect_filled(flag, 0.0, pal.accent);
    }
    p.text(flag.center(), Align2::CENTER_CENTER, time, font, on_accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fitted waveform jumps where the music jumps: after the joint it shows the slice the clip
    /// plays from there, not the media that follows on (which would make a fit look like a trim).
    #[test]
    fn hyprcut_fitted_waveform_follows_the_pieces_it_plays() {
        let s = |x: f64| Tick::from_seconds_f64(x);
        let mut it = crate::hyprcut_widgets::test_clip(1, 1000.0, 3000.0); // 10 s to 30 s
        let rm = Remix {
            target: s(20.0),
            segments: 50.0,
            variations: 50.0,
            original: s(60.0),
            xfade: Tick::ZERO,
            pieces: vec![TickPiece { src: s(0.0), len: s(8.0) }, TickPiece { src: s(40.0), len: s(12.0) }],
        };
        rm.store(&mut it);
        let map = WaveMap(pieces(&it));
        let straight = WaveMap(None);
        assert_eq!(map.source_at(&it, s(14.0)), straight.source_at(&it, s(14.0)), "before the joint the music is as it was");
        assert!(map.source_at(&it, s(19.0)) > straight.source_at(&it, s(19.0)), "after it, the jumped-to part");
        assert_eq!(map.source_at(&it, s(19.0)), s(41.0));
        let f = fitted(&it).unwrap_or_default();
        assert_eq!(f.joints.len(), 1);
        assert!((f.joints[0] - 0.4).abs() < 1e-3, "the joint 8 s into a 20 s clip");
    }

    fn hex(v: u32) -> Color32 {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// His own theme (omarchy-setup, themes/jesper-makes/colors.toml).
    fn jesper_makes() -> Palette {
        Palette::from_toml(
            "accent = \"#d9733a\"\nbackground = \"#1d1612\"\ndark_background = \"#17120f\"\ndarker_background = \"#110d0b\"\n\
             lighter_background = \"#2a201a\"\nforeground = \"#efe3c9\"\nlight_foreground = \"#bfae90\"\nmuted = \"#6b5848\"\n\
             red = \"#cf4b4b\"\nyellow = \"#e7b04a\"\ngreen = \"#8fa660\"\ncyan = \"#6fa3a0\"\nblue = \"#5b8db8\"\nmagenta = \"#c27f97\"\n",
        )
    }

    #[test]
    fn a_track_is_known_by_its_name() {
        assert_eq!(role_of(TrackKind::Video, "TEMP MUSIC"), Role::Picture, "a picture track is picture whatever it is called");
        assert_eq!(role_of(TrackKind::Audio, "TEMP MUSIC"), Role::Music);
        assert_eq!(role_of(TrackKind::Audio, "TONEWOOD DRAFT VO"), Role::Voice);
        assert_eq!(role_of(TrackKind::Audio, "Voice-over"), Role::Voice);
        assert_eq!(role_of(TrackKind::Audio, "Clip sound"), Role::ClipSound);
        assert_eq!(role_of(TrackKind::Audio, "Audio 2"), Role::ClipSound, "a name that says nothing is camera sound");
        assert_eq!(role_of(TrackKind::Audio, "Volvo"), Role::ClipSound, "vo counts as a word only");
        assert_eq!(role_of(TrackKind::Audio, "SFX"), Role::Effects);
        assert_eq!(role_of(TrackKind::Audio, "Foley"), Role::Effects);
    }

    #[test]
    fn no_sound_colour_sits_on_the_accent_and_all_three_differ() {
        for p in [Palette::RISTRETTO, jesper_makes(), Palette { accent: hex(0x1e66f5), blue: hex(0x1e66f5), ..jesper_makes() }] {
            let sound = [Role::ClipSound, Role::Voice, Role::Music].map(|r| role_color(p, r));
            assert!(sound[0] != sound[1] && sound[1] != sound[2] && sound[0] != sound[2]);
            if dist(p.blue, p.accent) >= TOO_NEAR {
                assert!(sound.iter().all(|c| dist(*c, p.accent) >= TOO_NEAR), "a spare blue takes the place of a colour near the accent");
            }
        }
        let p = jesper_makes();
        assert_eq!(role_color(p, Role::ClipSound), p.blue, "honey sits near his teak accent, so camera sound is blue");
        assert_eq!(role_color(p, Role::Picture), p.soft, "picture has no hue of its own");
    }

    #[test]
    fn a_quiet_track_and_a_switched_off_clip_step_back() {
        let p = jesper_makes();
        let live = Now { role: Role::Voice, quiet: false, lit: false, on: true, own: None, swatch: None };
        let quiet = Now { quiet: true, ..live };
        assert_eq!(hue(p, quiet), p.dim, "a muted track loses its colour");
        assert_ne!(hue(p, live), p.dim);
        let near_lane = |c: Color32| dist(c, lane(p));
        assert!(near_lane(body_color(p, quiet, true, false)) < near_lane(body_color(p, live, true, false)));
        assert!(near_lane(body_color(p, live, false, false)) < near_lane(body_color(p, live, true, false)));
        assert!(near_lane(body_color(p, live, true, true)) > near_lane(body_color(p, live, true, false)), "a selected clip stands out further");
        let own = Now { own: Some(hex(0xff00ff)), ..live };
        assert_eq!(hue(p, own), hex(0xff00ff), "a colour he gave the clip wins over the role");
    }

    #[test]
    fn a_length_drops_its_leading_zero_groups() {
        assert_eq!(short_time("00:00:13:20"), "13:20");
        assert_eq!(short_time("00:08:50:00"), "08:50:00");
        assert_eq!(short_time("01:51:47:14"), "01:51:47:14");
        assert_eq!(short_time("00;00;13;20"), "13;20");
        assert_eq!(short_time("00:00"), "00:00");
    }
}
