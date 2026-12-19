//! Fit mode on the timeline (Fit music wave 2, direction C; Jesper Makes fork, 16 Dec 2026).
//!
//! Jesper, after picking C: "most fitting jobs is done quickly on the timeline. A separate window
//! robs you for the feel of how the track fits to the images." So there are two ways in:
//!
//! - **The quick path.** Drag a music clip's right edge with the Fit Music tool, or with Shift+Alt
//!   on the Selection tool: the clip shows the fitted result live while it is dragged (its pieces,
//!   a notch at each joint, the length), the edge snaps to the film's cuts and markers, the joints
//!   sit on bar lines, and the release fits it as one undo step ([`frame`] makes the preview,
//!   `hyprcut_timeline.rs` draws it). The right-click targets stay one click.
//! - **Fit mode**, for the finer work: the music lane grows tall in place, with the picture still
//!   visible above it. On top, the track's map (the whole file, its sections, keep and skip marks,
//!   hit points) with ribbons down to where each piece is heard; under it the fitted clip at film
//!   scale, each piece its own waveform; a handle at each joint to drag (it snaps to bars; Alt drags
//!   off the beat); while a joint is worked on, the ghosts (dashed: above, what plays if the joint
//!   moves later; below, if it moves earlier) and a match bar per beat; the film's cuts as faint
//!   snap lines. The inspector (`hyprcut_fit_inspector.rs`) sits in the top right column, so
//!   neither the picture nor the timeline is covered.
//!
//! Keys in fit mode: Left/Right pick a joint, Shift+Left/Right move it a bar, Tab next best,
//! L listen, K keep, X skip, H hit point (on what was dragged on the map), 1 to 3 a choice,
//! +/- a bar longer or shorter, Space hear it, Enter done, Esc closes the lane (or cancels a drag).
//! F opens fit mode on the selected music clip. Every change is one undo step.
//!
//! All data comes through `hyprcut_fit_data.rs` (stand-ins until the engine has the wave 2
//! commands). Changes go through `hyprcut_music_fit::change`, so the track is never read on the
//! UI thread. Hooks (one line each): `panels/timeline.rs` ([`frame`], [`draw`], [`interact`],
//! [`tool`]), `panels/timeline/model.rs` ([`track_height`]), `app/keys.rs` ([`keys`]). The edge
//! drag snaps to cuts and markers through the timeline's own snapping. Stock with the skin off.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_project::{ClipId, Sequence, TrackId, TrackItem, TrackKind};
use filmcraft_render::remix::TickPiece;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;
use crate::hyprcut::{Palette, enabled, palette};
use crate::hyprcut_fit_data::{self as fd, Ghost, Info, InfoReply, MatchBar, Piece};
use crate::hyprcut_timeline::{Role, mix, role_color, role_of, wash};
use crate::hyprcut_tl_layout::Layout;

/// How tall the lane grows at most, and at least.
const LANE_MAX: f32 = 340.0;
const LANE_MIN: f32 = 250.0;
/// Waveform peaks: one (min, max) per 256 samples at 48 kHz.
const PEAKS_PER_SECOND: f64 = 48_000.0 / 256.0;
/// How far the ghosts reach from the joint, in bars.
const GHOST_BARS: i32 = 4;
/// Half the width of a joint handle's grip, and of the zone that takes the press.
const GRIP: f32 = 5.0;
const GRAB: f32 = 7.0;

// --- state -----------------------------------------------------------------------------------------

/// Fit mode, while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub clip: ClipId,
    /// The joint being worked on.
    pub joint: Option<usize>,
    pub drag: Option<JointDrag>,
    /// A stretch of the source dragged on the map: (where the press was, where the pointer is).
    pub map_drag: Option<(f64, f64)>,
    /// The stretch last dragged on the map, for K, X and H.
    pub span: Option<(f64, f64)>,
    /// Scroll the lane into view on the next frame.
    pub reveal: bool,
    /// Give the selected joint's handle the keyboard focus on the next frame.
    pub focus_joint: bool,
    /// The video and sound split as it was before the lane took the empty room above the video
    /// tracks (put back on close); `None` until the lane has looked.
    pub split: Option<f32>,
}

/// A joint handle held by the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointDrag {
    pub joint: usize,
    /// Where the press was, on screen.
    pub grab_x: f32,
    /// How far the pointer has moved, in film seconds.
    pub d: f64,
    /// Alt: off the beat.
    pub off_beat: bool,
    /// The whole bars it moves (the bar under the pointer, or a better match next to it,
    /// [`fd::lean`]); set while dragging.
    pub bars: i32,
    /// It leans to a better match than the bar under the pointer.
    pub leaned: bool,
    /// How well it matches where it would land, 0 to 1, when the engine says.
    pub score: Option<f32>,
}

impl JointDrag {
    /// A joint just taken by the pointer at `grab_x`.
    pub fn new(joint: usize, grab_x: f32, off_beat: bool) -> JointDrag {
        JointDrag { joint, grab_x, d: 0.0, off_beat, bars: 0, leaned: false, score: None }
    }

    /// How far the joint moves: whole bars, or (Alt) exactly where the pointer is.
    pub fn snapped(&self, source: &fd::Source) -> f64 {
        if self.off_beat { self.d } else { f64::from(self.bars) * source.bar_len() }
    }
}

/// The live result of an edge drag: the clip, its new length (ticks) and the pieces it would play.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgePreview {
    pub clip: ClipId,
    pub length: Tick,
    pub pieces: Vec<(Tick, TickPiece)>,
    /// Why the pieces are only a sketch (the music is still being read, or the planner refuses
    /// this length); `None` when they are the engine's own plan, exactly what the release stores.
    pub sketch: Option<String>,
}

/// What an edge drag to one length shows: the pieces, and why they are a sketch (`None`: the
/// engine's plan).
type EdgePlan = (Rc<Vec<Piece>>, Option<String>);

#[derive(Default)]
struct Caches {
    /// Per clip: (key, info, waiting for the analysis).
    info: HashMap<u64, (u64, Rc<Info>, bool)>,
    ghost: HashMap<(u64, usize, i32), (u64, Rc<Ghost>)>,
    matches: HashMap<(u64, usize), (u64, Rc<Vec<MatchBar>>)>,
    map_cols: Option<(u64, Rc<Vec<(f32, u8)>>)>,
    wave_cols: Option<(u64, Rc<Vec<crate::hyprcut_fit_wave::Col>>)>,
    preview: Option<(u64, EdgePlan)>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static CACHE: RefCell<Option<Caches>> = const { RefCell::new(None) };
    static PREVIEW: RefCell<Option<EdgePreview>> = const { RefCell::new(None) };
}

fn with_cache<R>(f: impl FnOnce(&mut Caches) -> R) -> R {
    CACHE.with(|c| f(c.borrow_mut().get_or_insert_with(Caches::default)))
}

/// Fit mode as it is now (a copy).
pub fn open_state() -> Option<Open> {
    OPEN.with(|o| o.borrow().clone())
}

fn set_open(o: Option<Open>) {
    OPEN.with(|x| *x.borrow_mut() = o);
}

fn update(f: impl FnOnce(&mut Open)) {
    OPEN.with(|x| {
        if let Some(o) = x.borrow_mut().as_mut() {
            f(o);
        }
    });
}

/// The clip fit mode is open on.
pub fn open_clip() -> Option<ClipId> {
    OPEN.with(|o| o.borrow().as_ref().map(|o| o.clip))
}

/// The live edge-drag preview of `clip`, for the waveform and the joint marks.
pub fn edge_preview(clip: ClipId) -> Option<EdgePreview> {
    PREVIEW.with(|p| p.borrow().as_ref().filter(|p| p.clip == clip).cloned())
}

/// Open fit mode on `clip`: select it, bring the inspector's column forward, warm the analysis.
pub fn open(app: &mut FilmcraftApp, clip: ClipId) {
    if !enabled() {
        return;
    }
    if app.session.active_sequence().and_then(|q| q.find_item(clip)).is_none() {
        return;
    }
    if app.session.state.selection != [clip] {
        let _ = app.session.execute("timeline.select", json!({"clips": [clip.0]}));
    }
    let joint = app.session.active_sequence().and_then(|q| q.find_item(clip)).map(|(_, it)| fd::pieces_of(it).len()).filter(|n| *n > 1).map(|_| 0);
    set_open(Some(Open {
        clip,
        joint,
        drag: None,
        map_drag: None,
        span: None,
        reveal: true,
        focus_joint: joint.is_some(),
        split: open_state().and_then(|o| o.split),
    }));
    crate::hyprcut_fit_inspector::show_host(app);
    app.ui.status = tl!("Fit mode: drag a joint, K keep, X skip, H hit point. Enter is done, Esc closes the lane.").to_string();
}

/// Close fit mode (Enter, Esc, Done). Every change was its own undo step: nothing to commit.
pub fn close(app: &mut FilmcraftApp) {
    if let Some(o) = open_state() {
        if let Some(split) = o.split {
            app.ui.timeline.split = split;
        }
        set_open(None);
        app.ui.status = tl!("Fit mode closed.").to_string();
    }
}

// --- data, cached ------------------------------------------------------------------------------------

/// The bpm wave 1 remembers for `clip`, if any.
fn bpm(clip: ClipId) -> Option<f64> {
    crate::hyprcut_music_panel::bpm_of(clip)
}

/// What the engine (or the stand-in) says about `it`, asked again only when the film changes or a
/// warm-up finishes. Never reads the drive: a track not yet analysed is warmed on the worker, and
/// meanwhile the stand-in is shown with `waiting` set.
pub fn info(app: &mut FilmcraftApp, it: &TrackItem) -> (Rc<Info>, bool) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (app.session.revision, crate::hyprcut_music_fit::warmed(), it.start.0, it.duration.0, bpm(it.id).map(f64::to_bits)).hash(&mut h);
    let key = h.finish();
    if let Some((k, i, w)) = with_cache(|c| c.info.get(&it.id.0).cloned())
        && k == key
    {
        return (i, w);
    }
    let mut waiting = false;
    let got = match app.session.execute("hyprcut.music.fit.info", json!({"clip": it.id.0})).map_err(|e| e.to_string()).and_then(|v| fd::parse_info(&v)) {
        Ok(InfoReply::Info(i)) => Some(*i),
        Ok(InfoReply::NeedsAnalysis) => {
            waiting = true;
            crate::hyprcut_music_fit::warm(app, it.id);
            None
        }
        Err(e) => {
            log::debug!("fit info for clip {}: {e}; showing the stand-in", it.id.0);
            None
        }
    };
    let info = Rc::new(got.unwrap_or_else(|| fd::stand_in_info(it, bpm(it.id))));
    with_cache(|c| c.info.insert(it.id.0, (key, info.clone(), waiting)));
    (info, waiting)
}

/// The pieces fit mode draws for the clip: the fit's own, or the clip as one piece when unfitted.
fn pieces_now(info: &Info, it: &TrackItem) -> Vec<Piece> {
    match &info.fit {
        Some(f) if !f.pieces.is_empty() => f.pieces.clone(),
        _ => vec![Piece { source: it.source_in.seconds(), len: it.duration.seconds(), film: it.start.seconds() }],
    }
}

fn ghost(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, j: usize, bars: i32) -> Rc<Ghost> {
    let key = with_cache(|c| c.info.get(&it.id.0).map(|x| x.0)).unwrap_or(0);
    if let Some((k, g)) = with_cache(|c| c.ghost.get(&(it.id.0, j, bars)).cloned())
        && k == key
    {
        return g;
    }
    let real = app.session.execute("hyprcut.music.fit.ghost", json!({"clip": it.id.0, "joint": j, "bars": bars})).ok().and_then(|v| fd::parse_ghost(&v).ok());
    let g = Rc::new(real.unwrap_or_else(|| fd::stand_in_ghost(&info.source, &pieces_now(info, it), j, bars)));
    with_cache(|c| c.ghost.insert((it.id.0, j, bars), (key, g.clone())));
    g
}

fn match_bars(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, j: usize, peaks: Option<&[(f32, f32)]>) -> Rc<Vec<MatchBar>> {
    let key = with_cache(|c| c.info.get(&it.id.0).map(|x| x.0)).unwrap_or(0);
    if let Some((k, m)) = with_cache(|c| c.matches.get(&(it.id.0, j)).cloned())
        && k == key
    {
        return m;
    }
    let real = app.session.execute("hyprcut.music.fit.match", json!({"clip": it.id.0, "joint": j})).ok().and_then(|v| fd::parse_match(&v).ok());
    let m = match (real, info.fit.as_ref().and_then(|f| f.joints.get(j)), peaks) {
        (Some(m), _, _) => m,
        (None, Some(joint), Some(p)) => fd::stand_in_match(&info.source, joint, p, PEAKS_PER_SECOND),
        _ => Vec::new(),
    };
    // a stand-in waits for the peaks: not cached until it has them
    let m = Rc::new(m);
    if !m.is_empty() {
        with_cache(|c| c.matches.insert((it.id.0, j), (key, m.clone())));
    }
    m
}

/// The marks shown for a clip: the engine's stored settings (none on stand-in data).
pub fn marks(info: &Info, _clip: ClipId) -> fd::Settings {
    match &info.fit {
        Some(f) if !info.stand_in => f.settings.clone(),
        _ => fd::Settings::default(),
    }
}

/// Hit points (film seconds) of `clip` as last read, for the pins on the closed clip. Never asks
/// the engine: [`draw`] keeps the cache of the visible fitted clips fresh.
pub fn cached_hits(clip: ClipId) -> Vec<f64> {
    let Some((_, i, _)) = with_cache(|c| c.info.get(&clip.0).cloned()) else { return Vec::new() };
    marks(&i, clip).hits.iter().map(|h| h.film).collect()
}

// --- hooks: layout -----------------------------------------------------------------------------------

/// How tall the lane is for an audio area `area_h` points high with tracks `ah` high.
pub fn lane_height(ah: f32, area_h: f32) -> f32 {
    (area_h - 6.0).clamp(LANE_MIN, LANE_MAX).max(ah)
}

thread_local! {
    /// The sound pane's height in the last pass, for [`track_height`].
    static AREA_H: std::cell::Cell<f32> = const { std::cell::Cell::new(600.0) };
}

/// Hook, `panels/timeline/model.rs`: the height of a track. The track fit mode is open on grows
/// tall; every other track keeps `h`.
pub fn track_height(seq: &Sequence, track: TrackId, h: f32) -> f32 {
    let lane = if enabled() { open_clip().and_then(|c| seq.find_item(c)).map(|(t, _)| t) } else { None };
    if lane == Some(track) { lane_height(h, AREA_H.with(|a| a.get())) } else { h }
}

/// Hook, `panels/timeline.rs`, before the clips are drawn: close fit mode when its clip has gone,
/// scroll the lane into view when it opens, and make the live preview of an edge drag.
pub fn frame(app: &mut FilmcraftApp, seq: &Sequence, layout: &Layout) {
    PREVIEW.with(|p| *p.borrow_mut() = None);
    if !enabled() {
        return;
    }
    let pane = layout.content.max.y - layout.split_y;
    if pane > 0.0 {
        AREA_H.with(|a| a.set(pane));
    }
    if let Some(o) = open_state() {
        if o.split.is_none() {
            // the lane takes the empty room above the video tracks, so the picture tracks stay
            // in view right over the music
            let before = app.ui.timeline.split;
            let top = layout.rows.iter().filter(|r| r.kind == TrackKind::Video).map(|r| r.rect.min.y).fold(f32::INFINITY, f32::min);
            let empty = top - layout.content.min.y - 8.0;
            if empty.is_finite() && empty > 16.0 {
                app.ui.timeline.split = (before - empty / (layout.content.height() - 6.0).max(1.0)).max(0.12);
            }
            update(|x| x.split = Some(before));
            return; // the rows move: reveal the lane on the next frame
        }
        match seq.find_item(o.clip) {
            None => {
                if let Some(split) = o.split {
                    app.ui.timeline.split = split;
                }
                set_open(None);
            }
            Some((track, _)) if o.reveal => {
                if let Some(r) = layout.rows.iter().find(|r| r.track == track) {
                    app.ui.timeline.a_scroll = (app.ui.timeline.a_scroll + reveal_by(layout, r)).max(0.0);
                }
                update(|o| o.reveal = false);
            }
            _ => {}
        }
    }
    if let Some((clip, delta)) = remix_drag(app, seq)
        && let Some((_, it)) = seq.find_item(clip)
    {
        let it = it.clone();
        let length = (it.duration + delta).max(Tick(1));
        let (info, _) = info(app, &it);
        let (pieces, sketch) = edge_plan(app, &info, &it, length);
        let ticks = to_ticks(&pieces, it.start, length);
        PREVIEW.with(|p| *p.borrow_mut() = Some(EdgePreview { clip, length, pieces: ticks, sketch }));
    }
}

/// The running Fit Music edge drag: its clip and how far the edge has moved. The timeline reports
/// a running trim's delta per clip (`TlState::preview`); a music clip's trim with the Fit Music
/// tool, or the Shift+Alt fit drag ([`tool`]), is a remix.
fn remix_drag(app: &FilmcraftApp, seq: &Sequence) -> Option<(ClipId, Tick)> {
    if !app.tl.preview.is_running() {
        return None;
    }
    let remixing = app.ui.tool == crate::state::Tool::Remix || FIT_DRAG.with(|f| f.get());
    if !remixing {
        return None;
    }
    seq.audio_tracks.iter().flat_map(|t| t.items.iter()).find_map(|it| app.tl.preview.delta(it.id).map(|d| (it.id, d)))
}

/// How far to scroll the sound tracks so the lane shows whole, with no sliver of a track above it.
fn reveal_by(layout: &Layout, lane: &crate::hyprcut_tl_layout::Row) -> f32 {
    let shown = layout.shown(lane);
    let top = layout.split_y + 5.0; // the sound area starts under the divider
    // a lane cut at its foot scrolls up until it shows whole, or its top meets the area's top
    let mut d = if shown.height() <= 0.0 { lane.rect.min.y - top } else { (lane.rect.max.y - shown.max.y).min(lane.rect.min.y - top) };
    // then on past any track left half shown above the lane
    for r in layout.rows.iter().filter(|r| r.kind == TrackKind::Audio && r.rect.max.y <= lane.rect.min.y + 0.5) {
        let (a, b) = (r.rect.min.y - d, r.rect.max.y - d);
        if a < top - 0.5 && b > top + 0.5 {
            d += b - top;
        }
    }
    d
}

/// The pieces a drag of `it`'s edge to `length` previews (cached while the length, the film and
/// the analysis stay): the engine's own plan for that length (`hyprcut.music.fit.preview`, the
/// same code the release runs, with the clip's stored settings), so the joints do not jump when
/// he lets go. While the music is still being read (the worker was started when the drag began,
/// by [`info`]) or where the planner refuses the length, a quick sketch, labelled as such.
fn edge_plan(app: &mut FilmcraftApp, info: &Info, it: &TrackItem, length: Tick) -> EdgePlan {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (it.id.0, length.0, it.start.0, info.source.seconds.to_bits(), info.source.bars.len(), app.session.revision, crate::hyprcut_music_fit::warmed())
        .hash(&mut h);
    let key = h.finish();
    if let Some((k, p)) = with_cache(|c| c.preview.clone())
        && k == key
    {
        return p;
    }
    // the length as the release sends it (`hyprcut_music_fit::drag_release`)
    let engine = match app
        .session
        .execute("hyprcut.music.fit.preview", json!({"clip": it.id.0, "seconds": length.seconds()}))
        .map_err(|e| e.to_string())
        .and_then(|v| fd::parse_preview(&v))
    {
        Ok(fd::PreviewReply::Plan { pieces, .. }) => Ok(pieces),
        Ok(fd::PreviewReply::NeedsAnalysis) => {
            crate::hyprcut_music_fit::warm(app, it.id);
            Err(tl!("sketch, reading the music…").to_string())
        }
        Ok(fd::PreviewReply::Refused(why)) => Err(tlf!("will not fit: {why}", why = why)),
        Err(e) => Err(tlf!("sketch: {why}", why = e)),
    };
    let p = match engine {
        Ok(pieces) => (Rc::new(pieces), None),
        Err(why) => {
            let now = pieces_now(info, it);
            let total: f64 = now.iter().map(|p| p.len).sum();
            // the intro he has now keeps its share of the clip
            let share = if now.len() > 1 && total > 0.0 { (now[0].len / total).clamp(0.15, 0.7) } else { 0.4 };
            (Rc::new(fd::quick_plan(&info.source, length.seconds(), share, it.start.seconds())), Some(why))
        }
    };
    with_cache(|c| c.preview = Some((key, p.clone())));
    p
}

/// Pieces in film seconds as clip-relative ticks that tile `length` exactly.
fn to_ticks(pieces: &[Piece], start: Tick, length: Tick) -> Vec<(Tick, TickPiece)> {
    let mut out = Vec::with_capacity(pieces.len());
    let n = pieces.len();
    for (i, p) in pieces.iter().enumerate() {
        let at = (Tick::from_seconds_f64(p.film) - start).max(Tick::ZERO);
        let end = if i + 1 == n { length } else { (Tick::from_seconds_f64(p.film + p.len) - start).min(length) };
        if end > at {
            out.push((at, TickPiece { src: Tick::from_seconds_f64(p.source), len: end - at }));
        }
    }
    out
}

thread_local! {
    /// A Shift+Alt fit drag (Selection tool) is held: the panel keeps the Fit Music tool until the
    /// button comes up, so letting go of a key mid-drag does not change the gesture.
    static FIT_DRAG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Hook, `panels/timeline.rs` (the tool the panel gets): with the Selection tool, Shift+Alt over
/// the right edge of a music clip fits it (the same drag as the Fit Music tool). Shift+Alt was an
/// unlinked regular trim, which Alt alone still is unless Settings ▸ Trim lets the Selection tool
/// choose Roll and Ripple. `layout` is the panel's last pass.
pub fn tool(app: &FilmcraftApp, ctx: &egui::Context, layout: Option<&Layout>, stock: craft::timeline::ui::TimelineTool) -> craft::timeline::ui::TimelineTool {
    use craft::timeline::ui::TimelineTool;
    if !enabled() || app.ui.tool != crate::state::Tool::Selection {
        FIT_DRAG.with(|f| f.set(false));
        return stock;
    }
    let (down, mods, pos) = ctx.input(|i| (i.pointer.primary_down(), i.modifiers, i.pointer.hover_pos()));
    if FIT_DRAG.with(|f| f.get()) {
        if down {
            return TimelineTool::Remix;
        }
        FIT_DRAG.with(|f| f.set(false));
    }
    let Some(seq) = app.session.active_sequence() else { return stock };
    let over = layout.zip(pos).is_some_and(|(l, p)| fit_edge(seq, l, p));
    if !(over && fit_mods(mods)) {
        return stock;
    }
    if down {
        FIT_DRAG.with(|f| f.set(true));
    }
    TimelineTool::Remix
}

/// Shift+Alt and no Ctrl: the fit drag's keys.
pub fn fit_mods(mods: Modifiers) -> bool {
    mods.shift && mods.alt && !mods.command
}

/// Whether `pos` is on the right edge of a clip on a music track.
fn fit_edge(seq: &Sequence, layout: &Layout, pos: Pos2) -> bool {
    let Some(row) = layout.row_at(pos.y).filter(|r| r.kind == TrackKind::Audio) else { return false };
    let Some(tr) = seq.track(row.track).filter(|t| role_of(t.kind, &t.name) == Role::Music) else { return false };
    tr.items.iter().any(|it| {
        let (x0, x1) = (layout.x_of(it.start), layout.x_of(it.end()));
        let reach = GRAB.min((x1 - x0) / 3.0);
        (x1 - pos.x).abs() <= reach
    })
}

// --- hooks: drawing ----------------------------------------------------------------------------------

/// Where each layer of the lane goes, for a row `r` and a clip from `x0` to `x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub map: Rect,
    pub labels: Rect,
    pub ribbon: Rect,
    pub ghost_up: Rect,
    pub strip: Rect,
    pub waves: Rect,
    pub ghost_down: Rect,
    pub matches: Rect,
}

/// The lane's layers, top to bottom. The map spans the visible part of the clip, at least 240
/// points (or the view) so a short clip still has a readable map.
pub fn zones(r: Rect, x0: f32, x1: f32, view: Rect) -> Zones {
    let mut m0 = x0.max(view.min.x + 4.0);
    let mut m1 = x1.min(view.max.x - 4.0);
    if m1 - m0 < 240.0 {
        m1 = (m0 + 240.0).min(view.max.x - 4.0);
        m0 = (m1 - 240.0).max(view.min.x + 4.0);
    }
    let y = r.min.y;
    let h = r.height();
    let band = |a: f32, b: f32| Rect::from_min_max(pos2(r.min.x, y + a), pos2(r.max.x, y + b));
    let map = Rect::from_min_max(pos2(m0, y + 6.0), pos2(m1, y + 32.0));
    let labels = Rect::from_min_max(pos2(m0, y + 32.0), pos2(m1, y + 46.0));
    Zones {
        map,
        labels,
        ribbon: band(46.0, 60.0),
        ghost_up: band(60.0, 92.0),
        strip: band(94.0, 112.0),
        waves: band(112.0, (h - 62.0).max(150.0)),
        ghost_down: band((h - 60.0).max(152.0), (h - 28.0).max(184.0)),
        matches: band((h - 26.0).max(176.0), (h - 4.0).max(198.0)),
    }
}

/// The colour of piece `i`: the music colour in three shades (the number badge says it too).
pub fn shade(pal: Palette, i: usize) -> Color32 {
    let m = role_color(pal, Role::Music);
    match i % 3 {
        0 => m,
        1 => mix(m, pal.text, 0.38),
        _ => mix(m, pal.blue, 0.55),
    }
}

/// `m:ss.d`, the way the lane writes a time.
pub fn t1(s: f64) -> String {
    let neg = s < 0.0;
    let d = (s.abs() * 10.0).round() as u64;
    let (m, r) = (d / 600, d % 600);
    format!("{}{}:{:02}.{}", if neg { "-" } else { "" }, m, r / 10, r % 10)
}

fn peaks_of(app: &mut FilmcraftApp, ctx: &egui::Context, it: &TrackItem) -> Option<Arc<Vec<(f32, f32)>>> {
    crate::panels::timeline::request_peaks(app, ctx, it.item, it.audio_stream)
}

fn gain_of(peaks: &Arc<Vec<(f32, f32)>>) -> f32 {
    crate::hyprcut_fit_wave::gain_of(peaks)
}

/// The display height (0 to 1) of the sound between source seconds `a` and `b`: the mean of its
/// peaks, not the loudest, so a loud master still shows its beats instead of a solid block.
fn amp(peaks: &[(f32, f32)], a: f64, b: f64, gain: f32) -> f32 {
    let i0 = (a.max(0.0) * PEAKS_PER_SECOND) as usize;
    let i1 = ((b.max(0.0) * PEAKS_PER_SECOND) as usize).max(i0 + 1);
    let (sum, n) = peaks.iter().skip(i0).take(i1 - i0).fold((0f32, 0u32), |(s, n), (lo, hi)| (s + lo.abs().max(hi.abs()), n + 1));
    let m = sum / n.max(1) as f32;
    (m * gain).clamp(0.0, 1.0).powf(1.3)
}

/// The piece heard at film time `t`.
fn piece_at(pieces: &[Piece], t: f64) -> Option<(usize, &Piece)> {
    let i = pieces.partition_point(|p| p.film <= t).checked_sub(1)?;
    pieces.get(i).filter(|p| t < p.film + p.len + 1e-9).map(|p| (i, p))
}

/// Waveform columns of `pieces` from screen `xa` to `xb`: (height 0 to 1, piece index).
fn wave_columns(pieces: &[Piece], xa: f32, xb: f32, x_to_t: &dyn Fn(f32) -> f64, peaks: &[(f32, f32)], gain: f32) -> Vec<(f32, u8)> {
    let n = (xb - xa).max(0.0) as usize;
    (0..n)
        .map(|i| {
            let x = xa + i as f32;
            let (t0, t1) = (x_to_t(x), x_to_t(x + 1.0));
            match piece_at(pieces, t0) {
                Some((k, p)) => {
                    let s0 = p.source + (t0 - p.film);
                    let s1 = s0 + (t1 - t0).max(1.0 / PEAKS_PER_SECOND);
                    (amp(peaks, s0, s1, gain), k.min(254) as u8)
                }
                None => (0.0, 255),
            }
        })
        .collect()
}

fn draw_columns(p: &egui::Painter, cols: &[(f32, u8)], xa: f32, area: Rect, color: &dyn Fn(u8) -> Color32) {
    let mut mesh = egui::Mesh::default();
    let mid = area.center().y;
    let half = area.height() / 2.0;
    for (i, (h, k)) in cols.iter().enumerate() {
        let hh = h * half;
        if hh > 0.4 {
            let x = xa + i as f32;
            mesh.add_colored_rect(Rect::from_min_max(pos2(x, mid - hh), pos2(x + 1.0, mid + hh)), color(*k));
        }
    }
    p.add(mesh);
}

fn dashed_box(p: &egui::Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.0, c);
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for w in pts.windows(2) {
        p.add(egui::Shape::dashed_line(&[w[0], w[1]], s, 4.0, 3.0));
    }
}

fn hatch(p: &egui::Painter, r: Rect, c: Color32) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let mut x = r.min.x - r.height();
    while x < r.max.x {
        p.line_segment([pos2(x, r.max.y), pos2(x + r.height(), r.min.y)], Stroke::new(1.0, c));
        x += 5.0;
    }
}

fn text_on(pal: Palette) -> Color32 {
    pal.desk
}

/// The marker named at film time `t`, if one is within a fifth of a second.
fn marker_at(seq: &Sequence, t: f64) -> Option<&str> {
    seq.markers.iter().find(|m| (m.start.seconds() - t).abs() < 0.2 && !m.name.is_empty()).map(|m| m.name.as_str())
}

/// The film's cuts (starts and ends of picture clips) from `a` to `b` seconds.
pub fn cuts(seq: &Sequence, a: f64, b: f64) -> Vec<f64> {
    let mut v: Vec<f64> =
        seq.video_tracks.iter().flat_map(|t| t.items.iter()).flat_map(|i| [i.start.seconds(), i.end().seconds()]).filter(|t| *t > a && *t < b).collect();
    v.sort_by(f64::total_cmp);
    v.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
    v
}

/// Hook, `panels/timeline.rs`, after the clips: the lane in fit mode, and the hover card of a
/// joint on a fitted clip when it is closed.
pub fn draw(app: &mut FilmcraftApp, ui: &egui::Ui, painter: &egui::Painter, seq: &Sequence, layout: &Layout) {
    if !enabled() {
        return;
    }
    let pal = palette();
    match open_state() {
        Some(o) => {
            if o.reveal {
                ui.ctx().request_repaint();
            }
            if let Some((track, it)) = seq.find_item(o.clip)
                && let Some(row) = layout.rows.iter().find(|r| r.track == track)
            {
                let it = it.clone();
                draw_lane(app, ui, painter, seq, layout, row.rect, layout.shown(row), &it, &o, pal);
            }
        }
        None => {
            // the closed fitted clips' hit points come from the info cache: keep it fresh
            let (a, b) = (layout.tick_at(layout.content.min.x), layout.tick_at(layout.content.max.x));
            let shown: Vec<TrackItem> = seq
                .audio_tracks
                .iter()
                .flat_map(|t| t.items.iter())
                .filter(|i| i.end() > a && i.start < b && filmcraft_render::remix::is_remixed(i))
                .take(32)
                .cloned()
                .collect();
            for it in &shown {
                info(app, it);
            }
            hover_card(app, ui, painter, seq, layout, pal);
        }
    }
}

/// What every layer of the lane drawing needs.
struct Paint<'a> {
    p: egui::Painter,
    pal: Palette,
    z: Zones,
    layout: &'a Layout,
    src: &'a fd::Source,
    /// The pieces as drawn: now, or as a held joint would leave them.
    pieces: Vec<Piece>,
    joints: Vec<fd::Joint>,
    /// The held joint and how far it moves (seconds).
    held: Option<(usize, f64)>,
    /// The held joint as the pointer holds it (bars, lean, score).
    drag: Option<JointDrag>,
    off_beat: bool,
    /// Why the held joint cannot go where it is held, as the planner says.
    refused: Option<String>,
    peaks: Option<Arc<Vec<(f32, f32)>>>,
    gain: f32,
}

impl Paint<'_> {
    fn x_of(&self, t: f64) -> f32 {
        self.layout.x_of(Tick::from_seconds_f64(t))
    }
    fn t_of(&self, x: f32) -> f64 {
        self.layout.tick_at(x).seconds()
    }
    /// Where source second `s` is on the map.
    fn sx(&self, s: f64) -> f32 {
        self.z.map.min.x + ((s - self.src.start) / self.src.seconds.max(1e-6)) as f32 * self.z.map.width()
    }
    fn view(&self) -> Rect {
        self.layout.content
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lane(
    app: &mut FilmcraftApp,
    ui: &egui::Ui,
    painter: &egui::Painter,
    seq: &Sequence,
    layout: &Layout,
    r: Rect,
    shown: Rect,
    it: &TrackItem,
    o: &Open,
    pal: Palette,
) {
    let view = layout.content;
    let clip_rect = shown.intersect(view);
    if clip_rect.height() <= 0.0 {
        return;
    }
    let (info, waiting) = info(app, it);
    let reading = waiting || crate::hyprcut_music_fit::reading(it.id);
    let peaks = peaks_of(app, ui.ctx(), it);
    let src = &info.source;
    let z = zones(r, layout.x_of(it.start), layout.x_of(it.end()), view);
    let base = pieces_now(&info, it);
    let held = o.drag.map(|d| (d.joint, d.snapped(src)));
    let off_beat = o.drag.is_some_and(|x| x.off_beat);
    // a held joint shows the planner's own result for that many bars (the rest re-planned around
    // it), or why it cannot go there; off the beat, the joint alone
    let mut refused = None;
    let bars = o.drag.map_or(0, |d| d.bars);
    let pieces: Vec<Piece> = match held {
        Some((j, _)) if !off_beat && bars != 0 => {
            let g = ghost(app, it, &info, j, bars);
            refused.clone_from(&g.refused);
            if g.pieces.is_empty() { base } else { g.pieces.clone() }
        }
        Some((j, d)) if d != 0.0 && off_beat => fd::moved(&base, j, d),
        _ => base,
    };
    let joints = fd::joints_of(&pieces, 0.0, &src.bars);
    let gain = peaks.as_ref().map_or(1.0, gain_of);
    let c = Paint { p: painter.with_clip_rect(clip_rect), pal, z, layout, src, pieces, joints, held, drag: o.drag, off_beat, refused, peaks, gain };
    // the lane: sunk, with a line at its top in the music colour
    let music = role_color(pal, Role::Music);
    c.p.rect_filled(Rect::from_min_max(pos2(view.min.x, r.min.y), pos2(view.max.x, r.max.y)), 0.0, mix(pal.well, pal.desk, 0.4));
    c.p.rect_filled(Rect::from_min_max(pos2(view.min.x, r.min.y), pos2(view.max.x, r.min.y + 1.0)), 0.0, wash(music, 0.6));
    let marks = marks(&info, it.id);
    draw_map(&c, &marks, o);
    if reading {
        let g = c.p.layout_no_wrap(tl!("Reading the music…").to_string(), Tokens::ui(11.0), pal.text);
        let bg = Rect::from_center_size(z.map.center(), g.size() + vec2(14.0, 6.0));
        c.p.rect_filled(bg, 0.0, wash(pal.desk, 0.9));
        c.p.galley(bg.min + vec2(7.0, 3.0), g, pal.text);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }
    draw_ribbons(&c);
    draw_cuts(&c, seq);
    draw_pieces(&c);
    let worked = held.map(|h| h.0).or(o.joint);
    if let Some(j) = worked {
        draw_worked(app, it, &info, &c, j);
    }
    for h in &marks.hits {
        let label = match marker_at(seq, h.film) {
            Some(n) => tlf!("hit {at} on {marker}", at = t1(h.source), marker = n),
            None => tlf!("hit {at}", at = t1(h.source)),
        };
        pin(&c.p, pos2(c.x_of(h.film), z.waves.max.y - 12.0), pal, Some(&label));
    }
    draw_handles(&c, &info, worked);
    // the clip's end, dashed, where the film-scale result stops
    let end = c.x_of(it.end().seconds());
    c.p.add(egui::Shape::dashed_line(&[pos2(end, z.ribbon.min.y), pos2(end, z.matches.max.y)], Stroke::new(1.0, wash(pal.text, 0.6)), 5.0, 4.0));
    // the FIT badge at the map's left
    let fit = Rect::from_min_size(pos2(z.map.min.x - 34.0, z.map.min.y), vec2(28.0, 15.0));
    if fit.min.x > view.min.x {
        c.p.rect_filled(fit, 0.0, pal.accent);
        c.p.text(fit.center(), Align2::CENTER_CENTER, tl!("FIT"), Tokens::semibold(10.0), pal.desk);
    }
}

/// The map: the whole track, the stretches the pieces use in their shades, sections, keep and skip
/// marks, hit points, and the stretch being dragged.
fn draw_map(c: &Paint, marks: &fd::Settings, o: &Open) {
    let (p, pal, z, src) = (&c.p, c.pal, c.z, c.src);
    p.rect_filled(z.map, 0.0, pal.desk);
    if let Some(pk) = c.peaks.as_deref() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (pk.as_ptr() as usize, z.map.min.x.to_bits(), z.map.max.x.to_bits(), src.start.to_bits(), src.seconds.to_bits()).hash(&mut h);
        for pc in &c.pieces {
            (pc.source.to_bits(), pc.len.to_bits()).hash(&mut h);
        }
        let key = h.finish();
        let cols = match with_cache(|x| x.map_cols.clone()) {
            Some((k, cols)) if k == key => cols,
            _ => {
                let w = z.map.width().max(1.0);
                let cols: Vec<(f32, u8)> = (0..w as usize)
                    .map(|i| {
                        let s0 = src.start + f64::from(i as f32 / w) * src.seconds;
                        let s1 = src.start + f64::from((i as f32 + 1.0) / w) * src.seconds;
                        let mid = (s0 + s1) / 2.0;
                        let k = c.pieces.iter().position(|pc| mid >= pc.source && mid < pc.source_end()).map_or(255, |k| k.min(254) as u8);
                        (amp(pk, s0, s1, c.gain), k)
                    })
                    .collect();
                let cols = Rc::new(cols);
                with_cache(|x| x.map_cols = Some((key, cols.clone())));
                cols
            }
        };
        let unused = wash(pal.soft, 0.28);
        draw_columns(p, &cols, z.map.min.x, z.map.shrink2(vec2(0.0, 2.0)), &|k| if k == 255 { unused } else { shade(pal, k as usize) });
    }
    // sections: a line at each start, the name under the map
    let font = Tokens::ui(10.0);
    for (i, s) in src.sections.iter().enumerate() {
        let x = c.sx(s.start);
        if i > 0 {
            p.rect_filled(Rect::from_min_max(pos2(x, z.map.min.y), pos2(x + 1.0, z.labels.max.y - 2.0)), 0.0, wash(pal.soft, 0.45));
        }
        if c.sx(s.end) - x > 18.0 {
            p.text(pos2(x + 3.0, z.labels.center().y), Align2::LEFT_CENTER, &s.name, font.clone(), pal.soft);
        }
    }
    for (a, b) in &marks.keep {
        let (xa, xb) = (c.sx(*a), c.sx(*b));
        let g = pal.voice;
        p.rect_filled(Rect::from_min_max(pos2(xa, z.map.min.y - 3.0), pos2(xb, z.map.min.y - 1.0)), 0.0, g);
        for x in [xa, xb - 2.0] {
            p.rect_filled(Rect::from_min_max(pos2(x, z.map.min.y - 3.0), pos2(x + 2.0, z.map.max.y)), 0.0, g);
        }
        p.text(pos2(xa + 4.0, z.map.min.y + 1.0), Align2::LEFT_TOP, tl!("keep"), Tokens::ui(9.5), g);
    }
    for (a, b) in &marks.skip {
        let rr = Rect::from_min_max(pos2(c.sx(*a), z.map.min.y), pos2(c.sx(*b).max(c.sx(*a) + 3.0), z.map.max.y));
        p.rect_filled(rr, 0.0, wash(pal.warn, 0.18));
        hatch(p, rr, wash(pal.warn, 0.8));
        p.text(pos2(rr.min.x, z.map.max.y + 1.0), Align2::LEFT_TOP, tl!("skip"), Tokens::ui(9.5), pal.warn);
    }
    for h in &marks.hits {
        pin(p, pos2(c.sx(h.source), z.map.max.y), pal, None);
    }
    if let Some((a, b)) = o.map_drag.or(o.span) {
        let (a, b) = (a.min(b), a.max(b));
        let r = Rect::from_min_max(pos2(c.sx(a), z.map.min.y - 1.0), pos2(c.sx(b).max(c.sx(a) + 2.0), z.map.max.y + 1.0));
        p.rect_stroke(r, 0.0, Stroke::new(1.5, pal.accent), StrokeKind::Outside);
    }
    p.rect_stroke(z.map, 0.0, Stroke::new(1.0, wash(pal.soft, 0.25)), StrokeKind::Outside);
}

/// Ribbons: from each piece's stretch on the map down to where it is heard.
fn draw_ribbons(c: &Paint) {
    let (top, bottom) = (c.z.labels.max.y, c.z.strip.min.y);
    for (i, pc) in c.pieces.iter().enumerate() {
        let (ma, mb) = (c.sx(pc.source), c.sx(pc.source_end()));
        let (fa, fb) = (c.x_of(pc.film), c.x_of(pc.film + pc.len));
        let col = shade(c.pal, i);
        if (mb - ma).abs() + (fb - fa).abs() > 1.0 {
            c.p.add(egui::Shape::convex_polygon(vec![pos2(ma, top), pos2(mb, top), pos2(fb, bottom), pos2(fa, bottom)], wash(col, 0.10), Stroke::NONE));
        }
        c.p.line_segment([pos2(ma, top), pos2(fa, bottom)], Stroke::new(1.0, wash(col, 0.55)));
    }
}

/// The film's cuts as faint snap lines; the one a held joint sits on lights up. Cuts closer than
/// a few points draw once, and all the dashes go out as one mesh (the cabin film has hundreds of
/// cuts in view).
fn draw_cuts(c: &Paint, seq: &Sequence) {
    let view = c.view();
    let held_x = c.held.and_then(|(j, _)| c.joints.get(j)).map(|jt| c.x_of(jt.film));
    let (y0, y1) = (c.z.ghost_up.min.y, c.z.waves.max.y);
    let faint = wash(c.pal.soft, 0.22);
    let mut mesh = egui::Mesh::default();
    let mut last = f32::NEG_INFINITY;
    let mut lit = None;
    for t in cuts(seq, c.t_of(view.min.x), c.t_of(view.max.x)) {
        let x = c.x_of(t).round();
        if held_x.is_some_and(|h| (h - x).abs() < 3.0) {
            lit = Some(x);
        }
        if x - last < 4.0 {
            continue;
        }
        last = x;
        let mut y = y0;
        while y < y1 {
            mesh.add_colored_rect(Rect::from_min_max(pos2(x, y), pos2(x + 1.0, (y + 3.0).min(y1))), faint);
            y += 6.0;
        }
    }
    c.p.add(mesh);
    if let Some(x) = lit {
        c.p.add(egui::Shape::dashed_line(&[pos2(x + 0.5, y0), pos2(x + 0.5, y1)], Stroke::new(1.0, c.pal.fx), 3.0, 3.0));
        c.p.text(pos2(x + 4.0, y0), Align2::LEFT_TOP, tl!("on the cut"), Tokens::ui(9.5), c.pal.fx);
    }
}

/// The strip over each piece (number, from and to) and the pieces' waveforms at film scale.
fn draw_pieces(c: &Paint) {
    let (p, pal, z, view) = (&c.p, c.pal, c.z, c.view());
    let font = Tokens::ui(10.5);
    for (i, pc) in c.pieces.iter().enumerate() {
        let (fa, fb) = (c.x_of(pc.film), c.x_of(pc.film + pc.len));
        let col = shade(pal, i);
        let strip = Rect::from_min_max(pos2(fa, z.strip.min.y), pos2(fb, z.strip.max.y));
        p.rect_filled(strip, 0.0, mix(col, pal.desk, 0.62));
        p.rect_filled(Rect::from_min_max(pos2(fa, z.waves.min.y), pos2(fb, z.waves.max.y)), 0.0, mix(col, pal.desk, 0.86));
        if fb - fa > 22.0 {
            let badge = Rect::from_min_size(pos2(fa.max(view.min.x) + 4.0, strip.min.y + 2.0), vec2(14.0, strip.height() - 4.0));
            p.rect_filled(badge, 0.0, col);
            p.text(badge.center(), Align2::CENTER_CENTER, format!("{}", i + 1), Tokens::semibold(10.0), text_on(pal));
            if fb - fa > 150.0 {
                let label = tlf!("{a} to {b}", a = t1(pc.source), b = t1(pc.source_end()));
                p.text(pos2(badge.max.x + 6.0, strip.center().y), Align2::LEFT_CENTER, label, font.clone(), pal.text);
            }
        }
    }
    let Some(pk) = c.peaks.as_deref() else { return };
    let (x0, x1) = (c.pieces.first().map_or(0.0, |p| c.x_of(p.film)), c.pieces.last().map_or(0.0, |p| c.x_of(p.film + p.len)));
    let xa = x0.max(view.min.x).floor();
    let xb = x1.min(view.max.x).ceil();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (xa.to_bits(), xb.to_bits(), c.layout.scroll.to_bits(), c.layout.pps.to_bits(), pk.as_ptr() as usize).hash(&mut h);
    for pc in &c.pieces {
        (pc.source.to_bits(), pc.len.to_bits(), pc.film.to_bits()).hash(&mut h);
    }
    let key = h.finish();
    let cols = match with_cache(|x| x.wave_cols.clone()) {
        Some((k, cols)) if k == key => cols,
        _ => {
            let cols = Rc::new(crate::hyprcut_fit_wave::columns(&c.pieces, xa, xb, &|x| c.t_of(x), pk, c.gain, &|_| 1.0));
            with_cache(|x| x.wave_cols = Some((key, cols.clone())));
            cols
        }
    };
    crate::hyprcut_fit_wave::paint(p, &cols, xa, z.waves.shrink2(vec2(0.0, 4.0)), &|k| shade(pal, k as usize));
}

/// At the joint being worked on: the two ghosts (dashed; above, the piece before it going on;
/// below, the piece after it starting earlier) and a bar per beat for how well it matches there.
fn draw_worked(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, c: &Paint, j: usize) {
    let Some(jt) = c.joints.get(j) else { return };
    let (p, pal, z, view) = (&c.p, c.pal, c.z, c.view());
    // four bars, or more when four would be too narrow to read at this zoom
    let bar_px = (c.src.bar_len() * c.layout.pps) as f32;
    let n = (GHOST_BARS as f32).max((140.0 / bar_px.max(1.0)).ceil()).min(16.0) as i32;
    let reach = f64::from(n) * c.src.bar_len();
    if let Some(pk) = c.peaks.as_deref() {
        let up = ghost(app, it, info, j, n);
        let down = ghost(app, it, info, j, -n);
        let shift = c.held.map_or(0.0, |(_, d)| d);
        for (g, row, a, b, label, k) in [
            (&up, z.ghost_up, jt.film, jt.film + reach, tlf!("{n} goes on", n = j + 1), j),
            (&down, z.ghost_down, jt.film - reach, jt.film, tlf!("{n} starts earlier", n = j + 2), j + 1),
        ] {
            let area = Rect::from_min_max(pos2(c.x_of(a), row.min.y + 2.0), pos2(c.x_of(b), row.max.y - 2.0));
            p.rect_filled(area, 0.0, wash(pal.desk, 0.85));
            if let Some(why) = &g.refused {
                hatch(p, area, wash(pal.soft, 0.35));
                p.text(pos2(area.min.x + 4.0, area.center().y), Align2::LEFT_CENTER, why, Tokens::ui(9.5), pal.soft);
            } else {
                // the ghost's own pieces, moved along with a held joint
                let gp: Vec<Piece> = g.pieces.iter().map(|q| Piece { film: q.film + shift, ..*q }).collect();
                let xa = area.min.x.max(view.min.x).floor();
                let cols = wave_columns(&gp, xa, area.max.x.min(view.max.x).ceil(), &|x| c.t_of(x), pk, c.gain);
                let col = wash(shade(pal, k), 0.55);
                draw_columns(p, &cols, xa, area.shrink2(vec2(0.0, 1.0)), &|_| col);
            }
            dashed_box(p, area, wash(pal.text, 0.7));
            // the name beside the box, never over its waveform: right of the one going on, left
            // of the one starting earlier
            let g = p.layout_no_wrap(label, Tokens::ui(10.0), pal.text);
            let size = g.size() + vec2(6.0, 2.0);
            let left = if a < jt.film { area.min.x - size.x - 4.0 } else { area.max.x + 4.0 };
            let tag = Rect::from_min_size(pos2(left, area.center().y - size.y / 2.0), size);
            p.rect_filled(tag, 0.0, wash(pal.desk, 0.85));
            p.galley(tag.min + vec2(3.0, 1.0), g, pal.text);
        }
    }
    let mb = match_bars(app, it, info, j, c.peaks.as_deref().map(Vec::as_slice));
    if mb.is_empty() {
        return;
    }
    let beat = 60.0 / c.src.bpm.max(1.0);
    let best = mb.iter().filter(|m| m.beats != 0 && m.possible).max_by(|a, b| a.score.total_cmp(&b.score)).map(|m| m.beats);
    let first = c.x_of(jt.film - 16.0 * beat);
    p.text(pos2(first - 8.0, z.matches.center().y), Align2::RIGHT_CENTER, tlf!("joint {n} match per beat", n = j + 1), Tokens::ui(9.5), pal.soft);
    for m in mb.iter() {
        let x = c.x_of(jt.film + f64::from(m.beats) * beat);
        if !m.possible {
            p.rect_filled(Rect::from_min_max(pos2(x - 1.0, z.matches.max.y - 3.0), pos2(x + 1.0, z.matches.max.y)), 0.0, wash(pal.soft, 0.3));
            continue;
        }
        let h = (m.score * (z.matches.height() - 4.0)).max(1.0);
        let (w, col) = match m.beats {
            0 => (3.0, pal.text),
            b if Some(b) == best => (3.0, pal.fx),
            _ => (2.0, wash(pal.soft, 0.6)),
        };
        p.rect_filled(Rect::from_min_max(pos2(x - w / 2.0, z.matches.max.y - h), pos2(x + w / 2.0, z.matches.max.y)), 0.0, col);
    }
}

/// The joint handles: a line down the pieces, a grip in the strip, the focus ring on the one being
/// worked on, a warning sign, and how far a held one moves.
fn draw_handles(c: &Paint, info: &Info, worked: Option<usize>) {
    let (p, pal, z) = (&c.p, c.pal, c.z);
    for jt in &c.joints {
        let x = c.x_of(jt.film);
        p.rect_filled(Rect::from_min_max(pos2(x - 1.5, z.strip.min.y), pos2(x + 1.5, z.waves.max.y + 6.0)), 0.0, wash(pal.desk, 0.8));
        p.rect_filled(Rect::from_min_max(pos2(x - 0.5, z.strip.min.y), pos2(x + 0.5, z.waves.max.y + 6.0)), 0.0, pal.text);
        let foot = z.waves.max.y;
        p.add(egui::Shape::convex_polygon(vec![pos2(x - 4.0, foot + 4.0), pos2(x + 4.0, foot + 4.0), pos2(x, foot + 9.0)], pal.text, Stroke::NONE));
        let grip = Rect::from_min_max(pos2(x - GRIP, z.strip.min.y), pos2(x + GRIP, z.strip.max.y));
        p.rect_filled(grip, 0.0, pal.text);
        for dx in [-1.5, 1.5] {
            p.rect_filled(Rect::from_min_max(pos2(x + dx - 0.5, grip.min.y + 4.0), pos2(x + dx + 0.5, grip.max.y - 4.0)), 0.0, pal.desk);
        }
        if worked == Some(jt.index) {
            p.rect_stroke(grip.expand(2.0), 0.0, Stroke::new(2.0, pal.accent), StrokeKind::Outside);
        }
        if info.fit.as_ref().and_then(|f| f.joints.get(jt.index)).is_some_and(|j| j.warn.is_some()) {
            let w = pos2(x + GRIP + 7.0, z.strip.center().y);
            p.add(egui::Shape::convex_polygon(vec![pos2(w.x, w.y - 5.0), pos2(w.x + 5.0, w.y + 4.0), pos2(w.x - 5.0, w.y + 4.0)], pal.fx, Stroke::NONE));
            p.text(w + vec2(0.0, 1.0), Align2::CENTER_CENTER, "!", Tokens::semibold(8.0), pal.desk);
        }
        let Some((_, d)) = c.held.filter(|(j, _)| *j == jt.index) else { continue };
        let drag = c.drag.filter(|x| x.joint == jt.index);
        let n = drag.map_or_else(|| fd::bars_moved(c.src, d), |x| x.bars);
        let txt = if let Some(why) = &c.refused {
            tlf!("{n} bars: {why}", n = format!("{n:+}"), why = why)
        } else if c.off_beat {
            tlf!("{d} s, off the beat", d = format!("{d:+.2}"))
        } else if n.abs() == 1 {
            tlf!("{n} bar", n = format!("{n:+}"))
        } else {
            tlf!("{n} bars", n = format!("{n:+}"))
        };
        held_tag(p, pal, pos2(x + 8.0, z.waves.min.y + 4.0), txt, c.refused.is_some(), drag.filter(|_| !c.off_beat));
    }
}

/// The tag beside a held joint: how far it moves, how well it matches there (a number and a meter),
/// and, when it leaned off the bar under the pointer, that it did and that Alt holds it exactly.
fn held_tag(p: &egui::Painter, pal: Palette, at: Pos2, moved: String, refused: bool, drag: Option<JointDrag>) {
    let score = drag.and_then(|d| d.score).filter(|_| !refused);
    let head = match score {
        Some(s) => tlf!("{moved} · match {pct} %", moved = moved, pct = (s * 100.0).round()),
        None => moved,
    };
    let g = p.layout_no_wrap(head, Tokens::semibold(10.5), pal.desk);
    let lean =
        drag.filter(|d| d.leaned).map(|_| p.layout_no_wrap(tl!("leaned to a better match · Alt holds it exactly").to_string(), Tokens::ui(10.0), pal.text));
    let meter_w = if score.is_some() { 34.0 } else { 0.0 };
    let w = g.size().x + 8.0 + if meter_w > 0.0 { meter_w + 6.0 } else { 0.0 };
    let tag = Rect::from_min_size(at, vec2(w, g.size().y + 4.0));
    p.rect_filled(tag, 0.0, if refused { pal.warn } else { pal.accent });
    p.galley(tag.min + vec2(4.0, 2.0), g, pal.desk);
    if let Some(s) = score {
        // the meter: a rail in the tag's text colour, filled as far as the match goes
        let rail = Rect::from_min_size(pos2(tag.max.x - meter_w - 5.0, tag.center().y - 2.5), vec2(meter_w, 5.0));
        p.rect_stroke(rail, 0.0, Stroke::new(1.0, pal.desk), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_size(rail.min, vec2(meter_w * s.clamp(0.0, 1.0), rail.height())), 0.0, pal.desk);
    }
    if let Some(l) = lean {
        let r = Rect::from_min_size(pos2(tag.min.x, tag.max.y + 2.0), l.size() + vec2(8.0, 3.0));
        p.rect_filled(r, 0.0, wash(pal.desk, 0.9));
        p.rect_stroke(r, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
        p.galley(r.min + vec2(4.0, 1.5), l, pal.text);
    }
}

/// A hit point pin: a yellow head with a stem, and a label beside it.
fn pin(p: &egui::Painter, foot: Pos2, pal: Palette, label: Option<&str>) {
    p.rect_filled(Rect::from_min_max(pos2(foot.x - 0.5, foot.y - 9.0), pos2(foot.x + 0.5, foot.y)), 0.0, pal.fx);
    p.circle_filled(pos2(foot.x, foot.y - 10.0), 4.0, pal.fx);
    p.circle_filled(pos2(foot.x, foot.y - 10.0), 1.5, pal.desk);
    if let Some(l) = label {
        let g = p.layout_no_wrap(l.to_string(), Tokens::ui(10.0), pal.fx);
        let r = Rect::from_min_size(pos2(foot.x + 8.0, foot.y - 17.0), g.size() + vec2(8.0, 3.0));
        p.rect_filled(r, 0.0, wash(pal.desk, 0.85));
        p.galley(r.min + vec2(4.0, 1.5), g, pal.fx);
    }
}

// --- closed: the hover card ----------------------------------------------------------------------------

/// The fitted clip and joint under the pointer, when fit mode is closed.
fn joint_under(seq: &Sequence, layout: &Layout, pos: Pos2) -> Option<(TrackItem, usize, Rect)> {
    let row = layout.row_at(pos.y).filter(|r| r.kind == TrackKind::Audio)?;
    let tr = seq.track(row.track)?;
    let t = layout.tick_at(pos.x);
    let it = tr.items.iter().find(|i| i.start <= t && t < i.end() && filmcraft_render::remix::is_remixed(i))?;
    let ps = fd::pieces_of(it);
    ps.iter()
        .skip(1)
        .enumerate()
        .map(|(j, p)| (j, layout.x_of(Tick::from_seconds_f64(p.film))))
        .find(|(_, x)| (x - pos.x).abs() <= 5.0)
        .map(|(j, _)| (it.clone(), j, layout.shown(row)))
}

fn hover_card(app: &mut FilmcraftApp, ui: &egui::Ui, painter: &egui::Painter, seq: &Sequence, layout: &Layout, pal: Palette) {
    if app.tl.preview.is_running() {
        return;
    }
    let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| layout.content.contains(*p)) else { return };
    let Some((it, j, row)) = joint_under(seq, layout, pos) else { return };
    let (info, _) = info(app, &it);
    let Some(jt) = info.fit.as_ref().and_then(|f| f.joints.get(j)).cloned() else { return };
    let x = layout.x_of(Tick::from_seconds_f64(jt.film));
    // the ghost: what piece j would play if it went on, dotted, under the piece labels at the
    // start of the next piece
    if let Some(peaks) = peaks_of(app, ui.ctx(), &it) {
        let reach = f64::from(GHOST_BARS) * info.source.bar_len();
        let g = ghost(app, &it, &info, j, GHOST_BARS);
        let b = layout.x_of(Tick::from_seconds_f64(jt.film + reach)).min(layout.x_of(it.end()));
        let b = b.max(x + 60.0);
        let area = Rect::from_min_max(pos2(x + 1.0, (row.min.y + 40.0).min(row.max.y - 12.0)), pos2(b, row.max.y - 3.0));
        let p = painter.with_clip_rect(row.intersect(layout.content));
        p.rect_filled(area, 0.0, wash(pal.desk, 0.8));
        let t_of = |x: f32| layout.tick_at(x).seconds();
        let cols = wave_columns(&g.pieces, area.min.x.floor(), area.max.x.ceil(), &t_of, &peaks, gain_of(&peaks));
        draw_columns(&p, &cols, area.min.x.floor(), area, &|_| wash(shade(pal, j), 0.6));
        dashed_box(&p, area, wash(pal.text, 0.8));
    }
    let id = egui::Id::unique(("hyprcut-fit-hover", it.id.0, j));
    egui::Area::new(id).order(egui::Order::Tooltip).fixed_pos(pos2(x - 150.0, row.min.y - 4.0)).pivot(Align2::LEFT_BOTTOM).interactable(false).show(
        ui.ctx(),
        |ui| {
            egui::Frame::new().fill(pal.tile).stroke(Stroke::new(1.0, wash(pal.soft, 0.4))).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
                ui.set_min_width(260.0);
                ui.label(
                    egui::RichText::new(tlf!("joint {n} · {at}", n = j + 1, at = t1(jt.film - it.start.seconds())))
                        .font(Tokens::semibold(12.5))
                        .color(pal.text),
                );
                ui.add_space(2.0);
                let line = |ui: &mut egui::Ui, s: String| ui.label(egui::RichText::new(s).font(Tokens::ui(11.5)).color(pal.soft));
                line(ui, tlf!("jumps from {a} to {b}", a = t1(jt.from), b = t1(jt.to)));
                line(ui, tlf!("skips {s} · fade {ms} ms", s = t1(jt.skips()), ms = (jt.fade * 1000.0).round()));
                if let Some(sc) = jt.score {
                    let pin = if jt.pinned { tl!(" · moved by hand").to_string() } else { String::new() };
                    line(ui, tlf!("match {pct} %{pin}", pct = (sc * 100.0).round(), pin = pin));
                }
                if let Some(w) = &jt.warn {
                    line(ui, format!("⚠ {w}"));
                }
                line(ui, tlf!("dotted: piece {n} if it went on", n = j + 1));
                if let Some(w) = &jt.warn {
                    ui.label(egui::RichText::new(format!("⚠ {w}")).font(Tokens::ui(11.5)).color(pal.fx));
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(tl!("F  fit mode   ·   drag the edge to fit again")).font(Tokens::ui(10.5)).color(pal.dim));
            });
        },
    );
    app.auto.add(
        &format!("timeline.fitJoint.{}.{}", it.id.0, j),
        Rect::from_center_size(pos2(x, row.center().y), vec2(10.0, row.height())),
        &tlf!("Joint {n}", n = j + 1),
    );
}

// --- hooks: interaction ----------------------------------------------------------------------------

/// Hook, `panels/timeline.rs`, after the stock interaction: in fit mode the lane takes the pointer
/// (the map, the joint handles, a click to place the playhead). With the Fit Music tool, a click on
/// a music clip opens fit mode.
pub fn interact(app: &mut FilmcraftApp, ui: &mut egui::Ui, seq: &Sequence, layout: &Layout) {
    if !enabled() {
        return;
    }
    let Some(o) = open_state() else {
        tool_click(app, ui, seq, layout);
        return;
    };
    let Some((track, it)) = seq.find_item(o.clip) else { return };
    let Some(row) = layout.rows.iter().find(|r| r.track == track) else { return };
    let it = it.clone();
    let shown = layout.shown(row).intersect(layout.content);
    if shown.height() <= 0.0 {
        return;
    }
    let (info, _) = info(app, &it);
    let src = info.source.clone();
    let z = zones(row.rect, layout.x_of(it.start), layout.x_of(it.end()), layout.content);
    let ctx = ui.ctx().clone();
    let alt = ctx.input(|i| i.modifiers.alt);
    // the lane under everything else: a click places the playhead
    let lane = ui.interact(shown, egui::Id::unique("hyprcut-fit-lane"), Sense::click());
    lane.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, tlf!("Fit lane: {name}", name = it.name)));
    app.auto.add("timeline.fitLane", shown, &tlf!("Fit lane: {name}", name = it.name));
    if lane.clicked()
        && let Some(p) = lane.interact_pointer_pos()
    {
        let t = layout.tick_at(p.x).max(Tick::ZERO);
        app.session.set_playhead(t);
    }
    // the map: drag a stretch for K, X and H
    let map = ui.interact(z.map.expand2(vec2(0.0, 3.0)).intersect(shown), egui::Id::unique("hyprcut-fit-map"), Sense::click_and_drag());
    map.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, tl!("Track map: drag a stretch, then K keep, X skip or H hit point")));
    app.auto.add_response("timeline.fitLane.map", &map, tl!("Track map: drag a stretch, then K keep, X skip or H hit point"));
    let s_of = |x: f32| src.start + f64::from(((x - z.map.min.x) / z.map.width().max(1.0)).clamp(0.0, 1.0)) * src.seconds;
    if map.hovered() {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
    }
    if map.drag_started()
        && let Some(p) = ctx.input(|i| i.pointer.press_origin())
    {
        let s = s_of(p.x);
        update(|o| o.map_drag = Some((s, s)));
    }
    if map.dragged()
        && let Some(p) = map.interact_pointer_pos()
    {
        let s = s_of(p.x);
        update(|o| {
            if let Some((a, _)) = o.map_drag {
                o.map_drag = Some((a, s));
            }
        });
    }
    if map.drag_stopped() {
        update(|o| {
            if let Some((a, b)) = o.map_drag.take() {
                o.span = ((a - b).abs() > 0.05).then_some((a.min(b), a.max(b)));
            }
        });
    }
    if map.clicked() {
        update(|o| o.span = None);
    }
    // the joint handles, one focusable control each
    let pieces = pieces_now(&info, &it);
    let joints = fd::joints_of(&pieces, 0.0, &src.bars);
    let focus = o.focus_joint;
    let mut commit: Option<(usize, f64, bool, i32)> = None;
    for jt in &joints {
        let x = layout.x_of(Tick::from_seconds_f64(jt.film));
        let hit = Rect::from_min_max(pos2(x - GRAB, z.strip.min.y), pos2(x + GRAB, z.waves.max.y + 8.0)).intersect(shown);
        if hit.width() <= 0.0 || hit.height() <= 0.0 {
            continue;
        }
        let id = egui::Id::unique(("hyprcut-fit-joint", it.id.0, jt.index));
        let r = ui.interact(hit, id, Sense::click_and_drag());
        let label = tlf!(
            "Joint {n}, at {at}: from {a} to {b}, skips {s}",
            n = jt.index + 1,
            at = t1(jt.film - it.start.seconds()),
            a = t1(jt.from),
            b = t1(jt.to),
            s = t1(jt.skips())
        );
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Slider, true, o.joint == Some(jt.index), &label));
        app.auto.add_response(&format!("timeline.fitLane.joint.{}", jt.index), &r, &label);
        if r.hovered() || r.dragged() {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if focus && o.joint == Some(jt.index) {
            r.request_focus();
            update(|o| o.focus_joint = false);
        }
        if r.clicked() {
            update(|o| o.joint = Some(jt.index));
            r.request_focus();
        }
        if r.drag_started() {
            let gx = ctx.input(|i| i.pointer.press_origin()).map_or(x, |p| p.x);
            update(|o| {
                o.joint = Some(jt.index);
                o.drag = Some(JointDrag::new(jt.index, gx, alt));
            });
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
            && let Some(mut d) = open_state().and_then(|o| o.drag).filter(|d| d.joint == jt.index)
        {
            d.d = f64::from(p.x - d.grab_x) / layout.pps.max(1e-9);
            d.off_beat = alt;
            (d.bars, d.leaned, d.score) = held_bars(app, &it, &info, jt.index, d.d, alt);
            update(|o| o.drag = Some(d));
            ctx.request_repaint();
        }
        if r.drag_stopped()
            && let Some(d) = open_state().and_then(|o| o.drag)
        {
            update(|o| o.drag = None);
            let moved = d.snapped(&src);
            if moved.abs() > 1e-6 {
                commit = Some((d.joint, moved, d.off_beat, d.bars));
            }
        }
    }
    if let Some((j, d, off, bars)) = commit {
        move_joint(app, &it, &pieces, j, d, off, bars);
    }
}

/// The bars a joint held `d` seconds from where it was moves, whether it leaned to a better match,
/// and how well it matches there. Whole bars lean toward a clearly better match within a bar of
/// the pointer ([`fd::lean`], scored by the engine's ghosts); with Alt (off the beat), or on
/// stand-in data, the bar under the pointer, unscored.
fn held_bars(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, j: usize, d: f64, off_beat: bool) -> (i32, bool, Option<f32>) {
    let bar = info.source.bar_len();
    let exact = if bar > 0.0 { d / bar } else { 0.0 };
    if off_beat || info.stand_in {
        return (fd::bars_moved(&info.source, d), false, None);
    }
    let mut score = |n: i32| -> Option<f32> {
        let g = ghost(app, it, info, j, n);
        (g.refused.is_none() && !g.pieces.is_empty()).then_some(g.score as f32)
    };
    let (n, leaned) = fd::lean(exact, &mut score);
    let at = if n == 0 { info.fit.as_ref().and_then(|f| f.joints.get(j)).and_then(|x| x.score) } else { score(n) };
    (n, leaned, at)
}

/// Commit a joint move: one undo step.
fn move_joint(app: &mut FilmcraftApp, it: &TrackItem, pieces: &[Piece], j: usize, d: f64, off_beat: bool, bars: i32) {
    let params = if off_beat {
        let from = pieces.get(j).map_or(0.0, Piece::source_end);
        json!({"clip": it.id.0, "joint": j, "source": from + d})
    } else {
        json!({"clip": it.id.0, "joint": j, "moveBars": bars})
    };
    joint_command(app, params);
}

/// Run `hyprcut.music.fit.joint` (on the worker, or the stand-in), saying why when it is refused.
pub fn joint_command(app: &mut FilmcraftApp, params: Value) {
    if let Err(e) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit.joint", params) {
        app.ui.status = tlf!("Fit music: {why}", why = e);
    }
}

/// With the Fit Music tool, a click on a music clip's body opens fit mode on it.
fn tool_click(app: &mut FilmcraftApp, ui: &egui::Ui, seq: &Sequence, layout: &Layout) {
    if app.ui.tool != crate::state::Tool::Remix || app.tl.preview.is_running() {
        return;
    }
    let ctx = ui.ctx();
    if !ctx.input(|i| i.pointer.primary_clicked()) {
        return;
    }
    let Some(p) = ctx.input(|i| i.pointer.interact_pos()).filter(|p| layout.content.contains(*p)) else { return };
    if let Some((clip, false)) = layout.clip_at(seq, p, 6.0)
        && music_clip(seq, clip)
    {
        open(app, clip);
    }
}

/// Whether `clip` is music: on a music track, or fitted already.
pub fn music_clip(seq: &Sequence, clip: ClipId) -> bool {
    seq.find_item(clip).is_some_and(|(t, it)| {
        filmcraft_render::remix::is_remixed(it) || seq.track(t).is_some_and(|t| t.kind == TrackKind::Audio && role_of(t.kind, &t.name) == Role::Music)
    })
}

// --- hooks: keys -------------------------------------------------------------------------------------

/// What a key does in fit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAct {
    Open,
    Done,
    Close,
    CancelDrag,
    PrevJoint,
    NextJoint,
    MoveJoint(i32),
    NextBest,
    Listen,
    Keep,
    Skip,
    Hit,
    Choice(usize),
    Longer,
    Shorter,
    HearIt,
}

/// The keys fit mode answers, in the order they are tried.
const KEYS: [(Modifiers, Key); 19] = [
    (Modifiers::NONE, Key::Escape),
    (Modifiers::NONE, Key::Enter),
    (Modifiers::SHIFT, Key::ArrowLeft),
    (Modifiers::SHIFT, Key::ArrowRight),
    (Modifiers::NONE, Key::ArrowLeft),
    (Modifiers::NONE, Key::ArrowRight),
    (Modifiers::NONE, Key::Tab),
    (Modifiers::NONE, Key::L),
    (Modifiers::NONE, Key::K),
    (Modifiers::NONE, Key::X),
    (Modifiers::NONE, Key::H),
    (Modifiers::NONE, Key::Num1),
    (Modifiers::NONE, Key::Num2),
    (Modifiers::NONE, Key::Num3),
    (Modifiers::NONE, Key::Plus),
    (Modifiers::NONE, Key::Equals),
    (Modifiers::NONE, Key::Minus),
    (Modifiers::NONE, Key::Space),
    (Modifiers::NONE, Key::F),
];

/// What `key` with `mods` does: in fit mode (`open`), with a joint held (`dragging`), or closed
/// with a music clip selected (`music_selected`). `None` leaves the key to the editor.
pub fn key_act(open: bool, dragging: bool, music_selected: bool, mods: Modifiers, key: Key) -> Option<KeyAct> {
    if !open {
        return (key == Key::F && mods.is_none() && music_selected).then_some(KeyAct::Open);
    }
    let plain = mods.is_none();
    Some(match key {
        Key::Escape if dragging => KeyAct::CancelDrag,
        Key::Escape => KeyAct::Close,
        Key::Enter => KeyAct::Done,
        Key::ArrowLeft if mods.shift_only() => KeyAct::MoveJoint(-1),
        Key::ArrowRight if mods.shift_only() => KeyAct::MoveJoint(1),
        Key::ArrowLeft if plain => KeyAct::PrevJoint,
        Key::ArrowRight if plain => KeyAct::NextJoint,
        Key::Tab if plain => KeyAct::NextBest,
        Key::L if plain => KeyAct::Listen,
        Key::K if plain => KeyAct::Keep,
        Key::X if plain => KeyAct::Skip,
        Key::H if plain => KeyAct::Hit,
        Key::Num1 if plain => KeyAct::Choice(0),
        Key::Num2 if plain => KeyAct::Choice(1),
        Key::Num3 if plain => KeyAct::Choice(2),
        Key::Plus | Key::Equals if plain || mods.shift_only() => KeyAct::Longer,
        Key::Minus if plain => KeyAct::Shorter,
        Key::Space if plain => KeyAct::HearIt,
        _ => return None,
    })
}

/// Hook, `app/keys.rs`, before the editor's shortcuts: the fit mode keys, and F on a selected music
/// clip. A focused text field keeps its keys; Enter, Space and Tab stay with a focused button in the
/// inspector. True when a key was taken.
pub fn keys(app: &mut FilmcraftApp, ctx: &egui::Context) -> bool {
    if !enabled() || ctx.text_edit_focused() {
        return false;
    }
    let open = open_state();
    let dragging = open.as_ref().is_some_and(|o| o.drag.is_some());
    let sel = &app.session.state.selection;
    let music_selected = sel.len() == 1 && app.session.active_sequence().is_some_and(|q| music_clip(q, sel[0]));
    // a focused control that is not ours (an inspector button) keeps Enter, Space, Tab and the arrows
    let ours = |id: egui::Id| open.as_ref().is_some_and(|o| (0..64).any(|j| egui::Id::unique(("hyprcut-fit-joint", o.clip.0, j)) == id));
    let foreign = ctx.memory(|m| m.focused()).is_some_and(|f| !ours(f));
    let mut act = None;
    ctx.input_mut(|i| {
        for (mods, key) in KEYS {
            if foreign && matches!(key, Key::Enter | Key::Space | Key::Tab | Key::ArrowLeft | Key::ArrowRight) {
                continue;
            }
            if let Some(a) = key_act(open.is_some(), dragging, music_selected, mods, key)
                && i.consume_key(mods, key)
            {
                act = Some(a);
                break;
            }
        }
    });
    let Some(act) = act else { return false };
    run_key(app, ctx, act);
    true
}

fn run_key(app: &mut FilmcraftApp, ctx: &egui::Context, act: KeyAct) {
    let sel = app.session.state.selection.first().copied();
    let Some(o) = open_state() else {
        if act == KeyAct::Open
            && let Some(c) = sel
        {
            open(app, c);
        }
        return;
    };
    let Some(it) = app.session.active_sequence().and_then(|q| q.find_item(o.clip)).map(|(_, it)| it.clone()) else { return };
    let (info, _) = info(app, &it);
    let n_joints = info.fit.as_ref().map_or(0, |f| f.joints.len());
    match act {
        KeyAct::Open => {}
        KeyAct::Done | KeyAct::Close => close(app),
        KeyAct::CancelDrag => update(|o| o.drag = None),
        KeyAct::PrevJoint | KeyAct::NextJoint if n_joints > 0 => update(|o| {
            let j = o.joint.unwrap_or(0) as i64 + if act == KeyAct::NextJoint { 1 } else { -1 };
            o.joint = Some(j.rem_euclid(n_joints as i64) as usize);
            o.focus_joint = true;
        }),
        KeyAct::MoveJoint(n) => {
            if let Some(j) = o.joint.filter(|j| *j < n_joints) {
                joint_command(app, json!({"clip": it.id.0, "joint": j, "moveBars": n}));
            }
        }
        KeyAct::NextBest => {
            if let Some(j) = o.joint.filter(|j| *j < n_joints) {
                joint_command(app, json!({"clip": it.id.0, "joint": j, "next": true}));
            }
        }
        KeyAct::Listen => {
            let at = o.joint.and_then(|j| info.fit.as_ref().and_then(|f| f.joints.get(j))).map(|j| j.film - 2.0).unwrap_or(it.start.seconds());
            hear(app, ctx, at);
        }
        KeyAct::HearIt => hear(app, ctx, it.start.seconds()),
        KeyAct::Keep | KeyAct::Skip | KeyAct::Hit => mark(app, &it, &info, act),
        KeyAct::Choice(n) => crate::hyprcut_fit_inspector::pick_choice(app, &it, &info, n),
        KeyAct::Longer | KeyAct::Shorter => {
            let bar = info.source.bar_len();
            let len = it.duration.seconds() + if act == KeyAct::Longer { bar } else { -bar };
            if len > 0.5 {
                crate::hyprcut_music_fit::request(app, it.id, crate::hyprcut_music_fit::Target::Seconds(len));
            }
        }
        KeyAct::PrevJoint | KeyAct::NextJoint => {}
    }
    ctx.request_repaint();
}

/// Play the film from `at` seconds, or stop it when it plays. Sound goes where the editor's does.
pub fn hear(app: &mut FilmcraftApp, ctx: &egui::Context, at: f64) {
    if !app.playback.playing {
        app.session.set_playhead(Tick::from_seconds_f64(at.max(0.0)));
    }
    if let Err(e) = crate::menus::invoke_command(app, ctx, "playback.toggle", json!({})) {
        app.ui.status = e;
    }
}

/// K, X, H: mark what was dragged on the map. With the engine's wave 2 the clip is fitted again
/// with the mark (one undo step); until then the mark is kept here and drawn, and the line says the
/// fit does not use it yet.
pub fn mark(app: &mut FilmcraftApp, it: &TrackItem, info: &Info, act: KeyAct) {
    let Some((a, b)) = open_state().and_then(|o| o.span) else {
        app.ui.status = tl!("Drag a stretch on the track's map first, then K, X or H.").to_string();
        return;
    };
    let mut s = marks(info, it.id);
    match act {
        KeyAct::Keep => s.keep.push((a, b)),
        KeyAct::Skip => s.skip.push((a, b)),
        _ => {
            // the music at the stretch's start, on the playhead (or the marker at it)
            let ph = app.session.playhead().seconds();
            let film = app
                .session
                .active_sequence()
                .and_then(|q| q.markers.iter().map(|m| m.start.seconds()).min_by(|x, y| (x - ph).abs().total_cmp(&(y - ph).abs())))
                .filter(|m| (m - ph).abs() < 0.5)
                .unwrap_or(ph);
            s.hits.push(fd::Hit { source: a, film });
        }
    }
    apply_settings(app, it, s);
    update(|o| o.span = None);
}

/// Fit the clip again with new marks.
pub fn apply_settings(app: &mut FilmcraftApp, it: &TrackItem, s: fd::Settings) {
    let hits: Vec<Value> = s.hits.iter().map(|h| json!({"source": h.source, "film": h.film})).collect();
    let p = json!({"clip": it.id.0, "to": "seconds", "seconds": it.duration.seconds(), "keep": s.keep, "skip": s.skip, "hits": hits});
    if let Err(e) = crate::hyprcut_music_fit::change(app, "hyprcut.music.fit", p) {
        app.ui.status = tlf!("Fit music: {why}", why = e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_fit_esc_closes_enter_is_done_and_esc_first_drops_a_held_joint() {
        let none = Modifiers::NONE;
        assert_eq!(key_act(true, false, false, none, Key::Escape), Some(KeyAct::Close));
        assert_eq!(key_act(true, false, false, none, Key::Enter), Some(KeyAct::Done));
        assert_eq!(key_act(true, true, false, none, Key::Escape), Some(KeyAct::CancelDrag), "Esc lets go of a joint before it closes the lane");
        // closed, the editor keeps its keys: F is Match Frame unless a music clip is selected
        assert_eq!(key_act(false, false, false, none, Key::Escape), None);
        assert_eq!(key_act(false, false, false, none, Key::F), None);
        assert_eq!(key_act(false, false, true, none, Key::F), Some(KeyAct::Open));
        assert_eq!(key_act(false, false, true, Modifiers::SHIFT, Key::F), None);
        // a chord with Ctrl is never taken (Ctrl+Z undoes a fit step)
        assert_eq!(key_act(true, false, false, Modifiers::COMMAND, Key::Z), None);
        assert_eq!(key_act(true, false, false, Modifiers::COMMAND, Key::K), None);
        assert_eq!(key_act(true, false, false, Modifiers::SHIFT, Key::ArrowRight), Some(KeyAct::MoveJoint(1)));
    }

    #[test]
    fn hyprcut_fit_every_listed_key_does_something_in_fit_mode() {
        for (mods, key) in KEYS {
            if key == Key::F {
                continue;
            }
            assert!(key_act(true, false, false, mods, key).is_some(), "{key:?}");
        }
    }

    #[test]
    fn hyprcut_fit_lane_layers_stack_inside_the_row() {
        let r = Rect::from_min_size(pos2(200.0, 400.0), vec2(1200.0, lane_height(56.0, 300.0)));
        let view = Rect::from_min_max(pos2(200.0, 300.0), pos2(1400.0, 1000.0));
        let z = zones(r, 210.0, 1300.0, view);
        let order = [z.map, z.labels, z.ribbon, z.ghost_up, z.strip, z.waves, z.ghost_down, z.matches];
        assert!(order.windows(2).all(|w| w[0].max.y <= w[1].min.y + 0.01), "top to bottom without overlap");
        assert!(order.iter().all(|x| x.min.y >= r.min.y && x.max.y <= r.max.y), "inside the lane");
        assert!(z.waves.height() >= 100.0, "the waveforms get the most room");
        // a short clip still gets a readable map
        let short = zones(r, 300.0, 320.0, view);
        assert!(short.map.width() >= 239.0);
        // a lane never shrinks a track and never grows past its cap
        assert!(lane_height(400.0, 200.0) >= 400.0);
        assert!(lane_height(56.0, 2000.0) <= LANE_MAX);
    }

    #[test]
    fn hyprcut_fit_held_joint_moves_in_whole_bars_unless_alt() {
        let (beats, bars) = fd::grid(0.0, 360.0, 111.0, 0.0);
        let src = fd::Source { start: 0.0, seconds: 360.0, bpm: 111.0, beats, bars, sections: Vec::new() };
        let bar = src.bar_len();
        // 2.4 bars out, leaned to bar 3 (a better match next to the pointer)
        let d = JointDrag { d: bar * 2.4, bars: 3, leaned: true, ..JointDrag::new(0, 0.0, false) };
        assert!((d.snapped(&src) - 3.0 * bar).abs() < 1e-9, "whole bars, where it leaned");
        let alt = JointDrag { off_beat: true, ..d };
        assert!((alt.snapped(&src) - bar * 2.4).abs() < 1e-9, "Alt: exactly where the pointer is, no lean");
    }

    #[test]
    fn hyprcut_fit_edge_preview_tiles_the_new_length() {
        let (beats, bars) = fd::grid(0.0, 360.0, 111.0, 0.0);
        let src = fd::Source { start: 0.0, seconds: 360.0, bpm: 111.0, beats, bars, sections: Vec::new() };
        let start = Tick::from_seconds_f64(12.0);
        let len = Tick::from_seconds_f64(61.3);
        let ps = fd::quick_plan(&src, len.seconds(), 0.4, start.seconds());
        let t = to_ticks(&ps, start, len);
        assert_eq!(t.first().map(|x| x.0), Some(Tick::ZERO));
        assert_eq!(t.iter().map(|x| x.1.len.0).sum::<i64>(), len.0, "exactly the dragged length");
        assert!(t.windows(2).all(|w| w[0].0 + w[0].1.len == w[1].0), "no gap, no overlap");
    }

    #[test]
    fn hyprcut_fit_times_read_as_minutes_seconds_and_tenths() {
        assert_eq!(t1(21.94), "0:21.9");
        assert_eq!(t1(174.5), "2:54.5");
        assert_eq!(t1(359.96), "6:00.0");
        assert_eq!(t1(-152.6), "-2:32.6");
    }
}
