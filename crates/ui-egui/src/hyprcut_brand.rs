//! Hyprcut identity (Jesper Makes fork, spec items 0.4 and 0.5): the name Tokigami, the red seal
//! and the `tokigami` wordmark, our own data folder, and the controlled load of a film (staged open,
//! the splash's words, loading line in the status bar).
//!
//! Everything here only acts when the skin is on ([`crate::hyprcut::enabled`]); with
//! `HYPRCUT_SKIN=off` the app is stock FilmCraft. Upstream files carry one or two line hooks.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use egui::{Color32, FontFamily, FontId, Pos2, Rect, pos2};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// What the window title, dialogs and the About box call the app.
pub const NAME: &str = "Tokigami";

/// The name of our own data folder (`$XDG_DATA_HOME/tokigami`, else `~/.local/share/tokigami`).
pub use filmcraft_engine::hyprcut_data::{DATA_FOLDER, data_dir_from};

// ------------------------------------------------------------------ data folder

/// Select our own data folder, unless the skin is off (`hyprcut_data::claim_given`). The desktop
/// app calls it once at start, before the window opens and any data is read; it moves an older
/// build's `hyprcut` folders first. A data folder `given` on the command line still wins.
pub fn claim_data_dir(given: Option<&std::path::Path>) {
    filmcraft_engine::hyprcut_data::claim_given(crate::hyprcut::enabled(), given);
}

// ------------------------------------------------------------------ wordmark

/// The seal's red, fixed whatever the Omarchy theme is (Jesper, 16 Dec 2026: the red seal).
pub const SEAL_RED: Color32 = Color32::from_rgb(0xff, 0x5a, 0x3c);
/// Text on a [`SEAL_RED`] fill: a near-black, since white on the seal red reads at only 3.1:1.
pub const INK_ON_SEAL_RED: Color32 = Color32::from_rgb(0x1c, 0x12, 0x10);

/// The seal's grid: the square of `design/tokigami-logo/svg/codex-02-mark.svg` (4 to 60 on its
/// 64 grid), one cell per unit, so every edge of the kanji lands where the SVG puts it.
pub(crate) const SEAL_CELLS: usize = 56;

/// The pixel 時 cut out of the seal, as rectangles on the SVG's 64 grid `(x0, y0, x1, y1)`: the
/// 日 frame (its two windows are [`SEAL_WINDOWS`]) and the strokes of 寺.
pub(crate) const SEAL_INK: [(u8, u8, u8, u8); 8] =
    [(8, 12, 28, 52), (40, 8, 46, 30), (32, 14, 54, 20), (30, 24, 56, 30), (46, 32, 52, 56), (30, 36, 56, 42), (40, 50, 52, 56), (32, 44, 38, 50)];
/// The two windows of 日, which stay red.
const SEAL_WINDOWS: [(u8, u8, u8, u8); 2] = [(14, 18, 22, 29), (14, 35, 22, 46)];

/// Which cells of the seal are red: the square, less the kanji. Row by row, top first.
pub(crate) fn seal_cells() -> [[bool; SEAL_CELLS]; SEAL_CELLS] {
    let mut red = [[true; SEAL_CELLS]; SEAL_CELLS];
    let mut set = |(x0, y0, x1, y1): (u8, u8, u8, u8), value: bool| {
        let cell = |v: u8| usize::from(v.saturating_sub(4)).min(SEAL_CELLS);
        for row in red.iter_mut().take(cell(y1)).skip(cell(y0)) {
            for c in row.iter_mut().take(cell(x1)).skip(cell(x0)) {
                *c = value;
            }
        }
    };
    for r in SEAL_INK {
        set(r, false);
    }
    for r in SEAL_WINDOWS {
        set(r, true);
    }
    red
}

/// Draw the Tokigami mark, the red pixel 時 seal (`design/tokigami-logo/svg/codex-02-mark.svg`),
/// `side` points square with its top left at `min`. The kanji is cut out: what is behind shows
/// through, on any theme. One mesh, so no seams between the cells.
pub fn paint_mark(painter: &egui::Painter, min: Pos2, side: f32) {
    if crate::hyprcut_fold_look::paint_mark(painter, min, side, None) {
        return; // the fold-time look trial draws its own mark
    }
    paint_mark_shaded(painter, min, side, |_, _| SEAL_RED);
}

/// The seal with each red cell's colour from `shade(column, row)`. One mesh, cells of one colour
/// side by side drawn as one rect, so no seams.
fn paint_mark_shaded(painter: &egui::Painter, min: Pos2, side: f32, shade: impl Fn(usize, usize) -> Color32) {
    let u = side / SEAL_CELLS as f32;
    let mut mesh = egui::Mesh::default();
    for (y, row) in seal_cells().iter().enumerate() {
        let mut x = 0;
        while x < SEAL_CELLS {
            if !row[x] {
                x += 1;
                continue;
            }
            let (from, colour) = (x, shade(x, y));
            while x < SEAL_CELLS && row[x] && shade(x, y) == colour {
                x += 1;
            }
            let r = Rect::from_min_max(pos2(min.x + from as f32 * u, min.y + y as f32 * u), pos2(min.x + x as f32 * u, min.y + (y + 1) as f32 * u));
            mesh.add_colored_rect(r, colour);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Draw the seal and then `tokigami` in JetBrains Mono, `height` points tall, left edge at
/// `left_center` (vertically centred). Returns the drawn rect.
pub fn paint_wordmark(painter: &egui::Painter, left_center: Pos2, height: f32) -> Rect {
    let p = crate::hyprcut::palette();
    let side = (height * 1.05).max(10.0);
    crate::hyprcut_busy::paint_mark(painter, pos2(left_center.x, left_center.y - side / 2.0), side);
    let galley = wordmark_text(painter.ctx(), height, p.text);
    let size = galley.size();
    let at = pos2(left_center.x + side + height * 0.45, left_center.y - size.y / 2.0);
    painter.galley(at, galley, p.text);
    Rect::from_min_max(pos2(left_center.x, (left_center.y - side / 2.0).min(at.y)), pos2(at.x + size.x, (left_center.y + side / 2.0).max(at.y + size.y)))
}

/// The `tokigami` of the wordmark, laid out (egui keeps the layout from frame to frame).
fn wordmark_text(ctx: &egui::Context, height: f32, colour: Color32) -> std::sync::Arc<egui::Galley> {
    let font = FontId::new((height * 0.9).max(8.0), FontFamily::Name("semibold".into()));
    ctx.fonts_mut(|f| f.layout_no_wrap("tokigami".to_string(), font, colour))
}

/// How wide [`paint_wordmark`] draws at `height`, worked out without drawing it (SP-11 B25: the
/// top bar drew the whole mark once more on a hidden painter, every frame, to measure it).
pub fn wordmark_width(ctx: &egui::Context, height: f32) -> f32 {
    let side = (height * 1.05).max(10.0);
    side + height * 0.45 + wordmark_text(ctx, height, crate::hyprcut::palette().text).size().x
}

/// Top bar hook: the wordmark first in the bar's start row (the bar lays its items out left to
/// right since the 16 Dec merge). With the skin off it draws nothing and takes no room.
pub fn topbar_mark(ui: &mut egui::Ui) {
    if !crate::hyprcut::enabled() || crate::hyprcut_look::topbar_start(ui) || crate::hyprcut_fold_look::topbar_start(ui) {
        return;
    }
    const H: f32 = 15.0;
    let width = wordmark_width(ui.ctx(), H);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width + 10.0, ui.available_height().max(H)), egui::Sense::hover());
    paint_wordmark(ui.painter(), pos2(rect.min.x + 4.0, rect.center().y), H);
}

// ------------------------------------------------------------------ controlled load
//
// A film opens in stages, and the window answers the whole time:
//
// 1. **opening**: a worker reads the project file and asks the drive about every media file
//    (`filmcraft_engine::hyprcut_prefetch`). The splash (`hyprcut_fold`) says how far.
// 2. the real `file.open` runs on the UI thread from the worker's answers: no drive call.
// 3. **loading**: the timeline is there and usable. Workers open the media files, draw the
//    waveforms and the thumbnails; the splash counts them and gives a percent.
// 4. **ready**: one line with the time it took and the longest UI frame of the load.

use filmcraft_engine::hyprcut_prefetch as prefetch;

/// An open that waits for its worker.
#[derive(Clone)]
struct Pending {
    params: Value,
    progress: Arc<prefetch::Progress>,
    fetched: Arc<Mutex<Option<prefetch::Prefetched>>>,
}

/// One project load, from the moment the open is asked for until its last background job ends.
#[derive(Clone, Default)]
struct Load {
    /// File name of the project, e.g. `door.fcproj`.
    name: String,
    /// The open was asked for; a worker is asking the drive what the open will ask.
    pending: Option<Pending>,
    /// The project instance the load is about (address of `Session::project_instance`).
    instance: usize,
    started: f64,
    /// When the film was installed (the timeline became usable).
    usable: Option<f64>,
    /// The most frame jobs (thumbnails, monitors) seen outstanding during this load.
    frames_peak: usize,
    /// The furthest the load has been, so the percent never runs backwards.
    fraction: f32,
    /// When everything was last seen idle (to end the load after a quiet spell).
    idle_since: Option<f64>,
    /// Set once the load ended: the summary line and when it was shown first.
    done: Option<(String, f64)>,
}

#[derive(Default)]
struct Tracker {
    load: Option<Load>,
    /// The project instance seen last frame, to notice opens that bypass the menu hook
    /// (the control channel's `engine.execute`).
    seen_instance: usize,
    replaying: bool,
    /// A film named on the command line, opened by the first frame, and the media named with it.
    at_start: Option<(String, Vec<String>)>,
    /// Media named on the command line without a film, imported after the first frame (SP-07).
    at_start_media: Vec<String>,
    /// The recovery session `--recover` asked for, recovered after the first frame (SP-07).
    at_start_recover: Option<String>,
}

static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Tracker) -> R) -> R {
    let mut g = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Tracker::default))
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn instance(app: &FilmcraftApp) -> usize {
    Arc::as_ptr(&app.session.project_instance) as usize
}

/// `apps/filmcraft/src/main.rs` hook: a film named on the command line is not opened before the
/// window exists (nothing on screen for as long as the drive takes); the first frame opens it
/// the controlled way. False with the skin off: the caller opens it as upstream does.
pub fn open_at_start(path: &str, media: Vec<String>) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    with(|t| t.at_start = Some((path.to_string(), media)));
    true
}

/// `main.rs` hook (SP-07): media named on the command line with no film are imported after the
/// first frame, through the window's import. False with the skin off: the caller imports now.
pub fn import_at_start(media: Vec<String>) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    with(|t| t.at_start_media = media);
    true
}

/// `main.rs` hook (SP-07): `--recover` recovers after the first frame, so the window shows first.
/// False with the skin off: the caller recovers now.
pub fn recover_at_start(id: &str) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    with(|t| t.at_start_recover = Some(id.to_string()));
    true
}

/// What `main.rs` put off until the first frame: a recovery, a film and its media, or media alone.
fn start_up(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let (recover, film, media) = with(|t| (t.at_start_recover.take(), t.at_start.take(), std::mem::take(&mut t.at_start_media)));
    if let Some(id) = recover {
        match app.session.execute("file.recover", json!({"id": id})) {
            Ok(r) => log::info!("recovered {r}"),
            Err(e) => {
                log::error!("recovery failed: {e}");
                app.status(e.to_string());
            }
        }
    }
    if let Some((path, media)) = film {
        match crate::menus::invoke(app, ctx, "file.open", json!({"path": path})) {
            Err(e) => app.status(e), // what came with a film that cannot be opened is not for another one
            Ok(v) if v["deferred"] == true => after_open(move |app, ctx| {
                if !media.is_empty() {
                    app.import_paths(ctx, media);
                }
            }),
            Ok(_) if !media.is_empty() => {
                app.import_paths(ctx, media);
            }
            Ok(_) => {}
        }
    }
    if !media.is_empty() {
        app.import_paths(ctx, media);
        if app.ui.mode == crate::state::Mode::Home {
            app.ui.mode = crate::state::Mode::Edit;
        }
    }
}

/// `menus::invoke_command` hook. From a menu (Open Recent, the start screen, a dropped file),
/// `file.open` does not run now: a worker first asks the drive everything the open will ask, and
/// [`tick`] runs the open from its answers. Returns the command's answer when it was put off;
/// `None` lets it run now (the control channel's `engine.execute`, which waits for the answer).
pub fn defer_open(app: &FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value, menu: bool) -> Option<Result<Value, String>> {
    if crate::hyprcut_names::hidden_command(id) {
        return Some(Err(crate::hyprcut_names::NOT_HERE.into()));
    }
    if let Some(r) = crate::hyprcut_premiere::defer(app, ctx, id, params, menu) {
        return Some(r); // a Premiere project is read on a worker
    }
    if !crate::hyprcut::enabled() || id != "file.open" {
        return None;
    }
    let path = params.get("path").and_then(Value::as_str)?.to_string();
    let now = ctx.input(|i| i.time);
    if with(|t| t.replaying) {
        return None;
    }
    let _ = crate::hyprcut_load::take_longest();
    let load = Load { name: file_name(&path), started: now, instance: instance(app), ..Default::default() };
    if !menu || cfg!(target_arch = "wasm32") {
        // The control channel waits for the answer: run now, but count the load from here.
        with(|t| t.load = Some(load));
        return None;
    }
    let pending = Pending { params: params.clone(), progress: Arc::default(), fetched: Arc::default() };
    let (services, find) = (app.session.services.clone(), app.session.prefs.media.find_media.clone());
    let (progress, slot, wake, file) = (pending.progress.clone(), pending.fetched.clone(), ctx.clone(), path.clone());
    let spawned = std::thread::Builder::new().name("hyprcut-prefetch".into()).spawn(move || {
        let fetched = prefetch::prefetch(services, &find, &file, &progress);
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(fetched);
        wake.request_repaint();
    });
    if spawned.is_err() {
        with(|t| t.load = Some(load));
        return None;
    }
    with(|t| t.load = Some(Load { pending: Some(pending), ..load }));
    ctx.request_repaint();
    Some(Ok(json!({"deferred": true, "path": path})))
}

type AfterOpen = Box<dyn FnOnce(&mut crate::FilmcraftApp, &egui::Context)>;

thread_local! {
    /// What runs once the deferred open has opened its film (RE-01: the media of an OS open).
    static AFTER_OPEN: std::cell::RefCell<Vec<AfterOpen>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Run `f` once the open that [`defer_open`] put off has opened its film; dropped if it fails.
pub fn after_open(f: impl FnOnce(&mut crate::FilmcraftApp, &egui::Context) + 'static) {
    AFTER_OPEN.with(|a| a.borrow_mut().push(Box::new(f)));
}

/// `hyprcut_premiere` hook: a Premiere project opened as a new film is a load from now on, so the
/// splash, the ready line and `tokigami-load.log` cover it as they cover a film.
pub fn start_load(app: &FilmcraftApp, ctx: &egui::Context, path: &str) {
    let _ = crate::hyprcut_load::take_longest();
    let now = ctx.input(|i| i.time);
    let inst = instance(app);
    with(|t| {
        t.seen_instance = inst; // the film is usable once the worker's film is installed, not now
        t.load = Some(Load { name: file_name(path), started: now, instance: inst, ..Default::default() });
    });
}

/// Per frame (from `app/frame.rs`): open a film named at start, run an open whose worker is done,
/// notice new projects, and follow the background work of the current load.
pub fn tick(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    crate::hyprcut_access::frame(app, ctx);
    crate::hyprcut::after_first_frame(ctx);
    crate::hyprcut_fold::before(ctx);
    crate::hyprcut_import_ahead::poll(app, ctx);
    crate::hyprcut_premiere::tick(app, ctx);
    start_up(app, ctx);
    let run = with(|t| {
        let pending = t.load.as_mut()?.pending.clone()?;
        let fetched = pending.fetched.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        t.replaying = true;
        if let Some(l) = t.load.as_mut() {
            l.pending = None;
        }
        Some((pending.params, fetched))
    });
    if let Some((params, fetched)) = run {
        let r = prefetch::replay(&fetched, || crate::menus::invoke(app, ctx, "file.open", params));
        with(|t| {
            t.replaying = false;
            if r.is_err() {
                t.load = None;
            }
        });
        let after = AFTER_OPEN.with(|a| std::mem::take(&mut *a.borrow_mut()));
        match r {
            Err(e) => app.status(e), // the film did not open: what was to follow it is dropped
            Ok(_) => after.into_iter().for_each(|f| f(app, ctx)),
        }
    }
    crate::hyprcut_load::tick_media(app, ctx);
    let now = ctx.input(|i| i.time);
    let inst = instance(app);
    let path = app.session.path.clone();
    with(|t| {
        if t.seen_instance != inst {
            t.seen_instance = inst;
            let first = t.load.as_ref().is_none_or(|l| l.done.is_some() || (l.instance != 0 && l.instance == inst));
            if let Some(l) = t.load.as_mut().filter(|l| l.pending.is_none() && l.done.is_none()) {
                l.instance = inst;
                l.usable = Some(now);
            } else if first && let Some(path) = &path {
                t.load = Some(Load { name: file_name(path), started: now, instance: inst, usable: Some(now), ..Default::default() });
            }
        }
    });
    let busy = with(|t| t.load.as_ref().is_some_and(|l| l.done.is_none() || now - l.done.as_ref().map_or(now, |d| d.1) < 4.0));
    if busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }
}

/// What is outstanding for the open project right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub clips: usize,
    pub media_done: usize,
    pub media_total: usize,
    pub media_running: bool,
    pub frames_outstanding: usize,
    pub waveforms_done: usize,
    pub waveforms_running: usize,
    pub jobs_running: usize,
    pub media_scan: bool,
}

fn work(app: &FilmcraftApp) -> Work {
    let clips = app.session.project.items.values().filter(|i| matches!(i.kind, filmcraft_project::ItemKind::Media(_))).count();
    let (waveforms_done, waveforms_running) = app.tl.peaks.hyprcut_counts();
    let jobs_running = app.session.jobs.iter().filter(|j| !j.progress.finished.load(Ordering::Relaxed)).count();
    let (media_done, media_total, media_running) = crate::hyprcut_load::media_progress();
    Work {
        clips,
        media_done,
        media_total,
        media_running,
        frames_outstanding: app.frames.pending_jobs(),
        waveforms_done,
        waveforms_running,
        jobs_running,
        media_scan: app.session.media_scan.is_some(),
    }
}

/// The counted parts of a load: `(name, done, of)`.
fn parts(w: &Work, frames_peak: usize) -> Vec<(&'static str, usize, usize)> {
    let mut parts = Vec::new();
    if w.media_total > 0 {
        parts.push(("media", w.media_done, w.media_total));
    }
    let wf_total = w.waveforms_done + w.waveforms_running;
    if wf_total > 0 {
        parts.push(("waveforms", w.waveforms_done, wf_total));
    }
    if frames_peak > 0 {
        parts.push(("thumbnails", frames_peak.saturating_sub(w.frames_outstanding), frames_peak));
    }
    parts
}

/// How far the load is, 0 to 1: everything counted so far, done against asked for.
pub fn fraction(w: &Work, frames_peak: usize) -> f32 {
    let (done, of) = parts(w, frames_peak).iter().fold((0usize, 0usize), |(d, o), p| (d + p.1, o + p.2));
    if of == 0 { 0.0 } else { (done as f32 / of as f32).clamp(0.0, 1.0) }
}

/// The percent to show for `fraction`: whole, rounded down, and never 100 while work remains.
pub fn percent(fraction: f32, busy: bool) -> u32 {
    let p = (fraction.clamp(0.0, 1.0) * 100.0).floor() as u32;
    if busy { p.min(99) } else { p }
}

/// What is being loaded, how many of how many: `media 137/502 · waveforms 20/244`.
pub fn detail_text(w: &Work, frames_peak: usize) -> String {
    let mut parts: Vec<String> = parts(w, frames_peak).iter().map(|(name, done, of)| format!("{name} {done}/{of}")).collect();
    if w.media_scan {
        parts.push("checking media on disk".into());
    }
    if w.jobs_running > 0 {
        parts.push(format!("{} job(s)", w.jobs_running));
    }
    parts.join(" · ")
}

/// The loading line for `name` at `w`, with `frames_peak` the most frame jobs seen outstanding.
pub fn loading_text(name: &str, w: &Work, frames_peak: usize) -> String {
    let detail = detail_text(w, frames_peak);
    let clips = if w.clips == 1 { "1 clip".to_string() } else { format!("{} clips", w.clips) };
    if detail.is_empty() { format!("loading {name}: {clips}") } else { format!("loading {name}: {clips}: {detail}") }
}

/// True while anything of the load is still running.
pub fn busy(w: &Work) -> bool {
    w.media_running || w.frames_outstanding > 0 || w.waveforms_running > 0 || w.jobs_running > 0 || w.media_scan
}

/// What the opening worker is doing, and how far when it counts.
fn opening_text(p: &prefetch::Progress) -> (String, Option<f32>) {
    let (done, total) = (p.done.load(Ordering::Relaxed), p.total.load(Ordering::Relaxed));
    match p.stage.load(Ordering::Relaxed) {
        prefetch::STAGE_READ => ("reading the film from the drive".into(), None),
        prefetch::STAGE_CHECK if total > 0 => (format!("finding media {}/{total}", done.min(total)), Some(done.min(total) as f32 / total as f32)),
        prefetch::STAGE_STILLS => ("checking stills".into(), Some(1.0)),
        _ => ("opening".into(), Some(1.0)),
    }
}

/// What the load shows right now.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    /// Stage 1: nothing to work on yet. Title, what the worker does, how far.
    Opening(String, String, Option<f32>),
    /// Stage 3: the timeline is usable. Title, the counts, how far (0 to 1) and as a percent.
    Loading(String, String, f32, u32),
    /// The summary, for a few seconds.
    Ready(String),
}

/// True while a film opens or loads (the busy seal moves), until its ready line.
pub fn loading() -> bool {
    with(|t| t.load.as_ref().is_some_and(|l| l.done.is_none()))
}

/// Follow the load one step and say what to show (None: nothing is loading).
fn shown(app: &FilmcraftApp, now: f64) -> Option<Shown> {
    let w = work(app);
    let done = with(|t| {
        let l = t.load.as_mut()?;
        if let Some(p) = &l.pending {
            let (text, frac) = opening_text(&p.progress);
            return Some((Shown::Opening(format!("opening {}", l.name), text, frac), None));
        }
        if let Some((text, at)) = &l.done {
            return (now - at < 4.0).then(|| (Shown::Ready(text.clone()), None));
        }
        if l.usable.is_none() && crate::hyprcut_premiere::busy() {
            return None; // its own card says how far the worker is
        }
        if l.usable.is_some() && w.clips == 0 && !busy(&w) {
            // A film with no media in it (New film) has nothing to load: no card, no ready line.
            // It used to wait out the quiet spell below and then say "ready: 0 clips" for 4 s,
            // the first thing a stranger saw after New film (firstrun 18 Dec 2026).
            t.load = None;
            return None;
        }
        l.frames_peak = l.frames_peak.max(w.frames_outstanding);
        if busy(&w) || now - l.started < 0.3 {
            l.idle_since = None;
        } else {
            let since = *l.idle_since.get_or_insert(now);
            if now - since > 0.6 {
                let secs = since - l.started;
                let longest = crate::hyprcut_load::take_longest();
                let clips = if w.clips == 1 { "1 clip".to_string() } else { format!("{} clips", w.clips) };
                let text = format!("{} ready: {clips}, loaded in {secs:.1} s, longest frame {longest:.0} ms", l.name);
                l.done = Some((text.clone(), now));
                return Some((Shown::Ready(text.clone()), Some(text)));
            }
        }
        l.fraction = l.fraction.max(fraction(&w, l.frames_peak));
        Some((Shown::Loading(format!("loading {}", l.name), detail_text(&w, l.frames_peak), l.fraction, percent(l.fraction, true)), None))
    })?;
    if let Some(line) = done.1 {
        note_load(app, line);
    }
    Some(done.0)
}

/// Keep the summary of each load in `tokigami-load.log` in the data folder (written by a thread:
/// the UI thread writes no file), so a load on another machine can be read back later.
fn note_load(app: &FilmcraftApp, line: String) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = app.session.persistence.as_ref().map(|p| p.data_dir.clone()) {
        let unix = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::thread::Builder::new().name("hyprcut-load-log".into()).spawn(move || {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(filmcraft_engine::hyprcut_settings::LOAD_LOG)) {
                let _ = writeln!(f, "{unix} {line}");
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, line);
}

/// Status bar hook (`app/frame.rs`): the loading line and its colour, or the stock `hint` and
/// `color` when nothing is loading or the skin is off. A status message (an error) wins.
/// The status bar's text: the loading line while a film loads (since the 16 Dec merge the bar's
/// colour is the framework's; the line's own accent is gone).
pub fn status_line(app: &FilmcraftApp, now: f64, hint: String) -> String {
    status_line_coloured(app, now, hint, Color32::PLACEHOLDER).0
}

fn status_line_coloured(app: &FilmcraftApp, now: f64, hint: String, color: Color32) -> (String, Color32) {
    if !crate::hyprcut::enabled() {
        return (hint, color);
    }
    let hint = crate::hyprcut_names::shown_owned(hint); // an error from the engine can name FilmCraft
    let accent = crate::hyprcut::palette().accent;
    let clips = work(app).clips;
    let clips = if clips == 1 { "1 clip".to_string() } else { format!("{clips} clips") };
    let line = match shown(app, now) {
        Some(Shown::Opening(title, text, _)) => Some((format!("{title}: {text}"), accent)),
        Some(Shown::Loading(title, detail, _, percent)) => Some((format!("{title}: {clips}: {percent} %: {detail}"), accent)),
        Some(Shown::Ready(text)) => Some((text, color)),
        None => None,
    };
    match line {
        // while loading, the loading line wins (a sticky notice such as "no audio device" would
        // hide it for the whole load); the "ready" summary gives way to a real status
        Some(s) if s.1 == accent || app.ui.status.is_empty() => s,
        _ => (hint, color),
    }
}

/// What the splash mutters while it works, written by Jesper (13 Dec 2026). Lowercase and
/// drawn like any system line: the joke is that the software stays serious.
const QUIPS: [&str; 51] = [
    "loading. locally. imagine that.",
    "your files are still your files.",
    "no account required. disturbing, isn't it.",
    "not contacting a server in california.",
    "checking your footage. not your subscription.",
    "you filmed it. we have to deal with it.",
    "apparently everything needed to be in 4k.",
    "{clips} clips. restraint is a learned skill.",
    "{clips} clips. a minimalist approach.",
    "loading the bits you will eventually cut out.",
    "some of this footage will have been worth it.",
    "importing evidence of questionable camera work.",
    "preserving your mistakes at full resolution.",
    "determining which silence is intentional.",
    "generating thumbnails of your poor decisions.",
    "loading audio you will replace with music.",
    "the camera was rolling. that much is clear.",
    "indexing several hours of almost doing something.",
    "locating the second half of your sentence.",
    "loading footage of things being moved slightly.",
    "recovering the artistic intent. if any.",
    "all frames accounted for. composition is your problem.",
    "decoding. taste is not a supported codec.",
    "the footage is raw. so is the software.",
    "reading the manual would not have helped.",
    "technically, this is a hobby.",
    "no shareholders were consulted.",
    "no annual commitment was necessary.",
    "free as in freedom. expensive as in storage.",
    "the source code is shorter than your footage.",
    "you could fix this yourself. that's the spirit.",
    "if this fails, you get to keep both pieces.",
    "some assembly was required. you chose arch.",
    "this would be a premium feature elsewhere.",
    "no cloud was harmed in the making of this film.",
    "the monthly bill remains zero.",
    "our entire marketing department is a markdown file.",
    "we spent the animation budget on nothing.",
    "no rounded corners were rendered.",
    "the mouse remains optional.",
    "no meeting was held about this progress bar.",
    "your productivity has been temporarily postponed.",
    "this is not a tutorial. you are on your own.",
    "working as documented. documentation pending.",
    "the remaining time is a philosophical question.",
    "time remaining: some.",
    "nothing has crashed. an encouraging development.",
    "still within the broad definition of working.",
    "the computer is doing its part.",
    "eventually, you will have to edit.",
    "the loading screen cannot improve the film.",
];

/// The Tokigami look's lines (16 Dec 2026): the same dry register, about folding time, creases,
/// paper, the seal and clocks. Jesper's own [`QUIPS`] stay for the Follow Omarchy look.
const FOLD_QUIPS: [&str; 51] = [
    "folding time. locally. no paper left the house.",
    "{clips} clips. that is a lot of paper.",
    "{clips} clips. we will need a bigger table.",
    "smoothing out the corners of the afternoon.",
    "finding the crease where the story bends.",
    "the clock has been asked to wait. it said no.",
    "pressing the hours flat under something heavy.",
    "counting pleats. losing count. starting over.",
    "time is paper. paper tears. we are being careful.",
    "inking the seal. it only goes on straight once.",
    "the seal is red. the ink was on offer.",
    "lining up the edges so the cuts meet.",
    "folding the boring part under. it is still there.",
    "a crane takes a thousand folds. a film takes more.",
    "the navigator has no map. only a timecode.",
    "steering by the playhead. it points somewhere.",
    "no time zones were consulted.",
    "this second is being reused. sustainably.",
    "unfolding the first take. it was the good one.",
    "one sheet of paper. many opinions about it.",
    "the margins are where the good bits hide.",
    "flattening a week of filming into an evening.",
    "every crease remembers. so does the undo history.",
    "the paper is thin. so is the drive's patience.",
    "the drive is spinning. time is not.",
    "measure twice. fold once.",
    "an hour of footage, folded into a minute of worry.",
    "the paper does not care what you meant.",
    "creasing slowly. sharp folds take time.",
    "turning the clock face down for a while.",
    "the past is loading. it was always slow.",
    "keeping the folds out of the faces.",
    "this fold was here before you. leave it.",
    "consulting the tide tables. for no reason.",
    "the frames are in order. that is half of editing.",
    "paper, time and coffee. standard equipment.",
    "pleating {clips} clips into something like a story.",
    "nothing is torn. a good start.",
    "the corners almost meet. almost is a style.",
    "dry ink. dry wit. dry footage.",
    "holding the clock by its hands.",
    "the hour hand is cooperating. the minute hand is not.",
    "folding the long take. it keeps unfolding.",
    "the stamp is ready. the film is not.",
    "a fold is a cut you can take back.",
    "carefully losing nothing.",
    "the timeline is longer than the table.",
    "sorting yesterday from the day before.",
    "the crease is the edit. the rest is paper.",
    "the paper is patient. the progress bar less so.",
    "sharpening the fold with a thumbnail.",
];

/// The sign-off when a film is loaded. Always this line.
pub const YOUR_TURN: &str = "right. your turn.";
/// The Tokigami look's sign-off.
pub const YOUR_FOLD: &str = "folded. your turn.";

/// A remark on the film's file name, when it asks for one.
fn name_quip(name: &str, fold: bool) -> Option<String> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_lowercase();
    if let Some(at) = stem.find("final_v") {
        let digits = stem[at + 7..].chars().take_while(char::is_ascii_digit).count();
        if digits > 0 {
            let rest = if fold { "a crease on a crease." } else { "words have lost their meaning." };
            return Some(format!("{}. {}", &stem[at..at + 7 + digits], t(rest)));
        }
    }
    if stem.contains("final") {
        return Some(t(if fold { "final. the paper has heard that before." } else { "final. we both know that's not true." }).into());
    }
    let draft = stem.split(|c: char| !c.is_alphanumeric()).find(|w| w.starts_with("draft"))?;
    Some(format!("{draft}. {}", t(if fold { "still soft at the folds." } else { "optimism detected." })))
}

/// A line through the translation system (English is the key).
fn t(s: &str) -> &str {
    crate::i18n::I18N.t(crate::i18n::lang(), s)
}

/// The line for a load of the film `name` with `clips` clips, `elapsed` seconds in, at `percent`,
/// in the look that is on.
pub fn quip(elapsed: f64, name: &str, clips: usize, percent: u32) -> String {
    quip_in(crate::hyprcut_look::tokigami(), elapsed, name, clips, percent)
}

/// [`quip`] for one set: `fold` the Tokigami lines, else Jesper's own. One line every four
/// seconds; the file name first, the wait remarked on at 30 and 60 seconds.
fn quip_in(fold: bool, elapsed: f64, name: &str, clips: usize, percent: u32) -> String {
    let elapsed = elapsed.max(0.0);
    let slot = (elapsed / 4.0) as usize;
    if percent >= 99 {
        return t(if fold { "the last fold is always the stiffest." } else { "the traditional difficult percent." }).into();
    }
    if (60.0..64.0).contains(&elapsed) {
        return t(if fold { "a whole minute folded. the clock wants it back." } else { "the documentary is now about this progress bar." }).into();
    }
    if (30.0..34.0).contains(&elapsed) {
        return t(if fold { "thirty seconds, pressed flat. they do not come back." } else { "you could have bought a faster computer. you bought a camera." })
            .into();
    }
    if slot == 0
        && let Some(line) = name_quip(name, fold)
    {
        return line;
    }
    let lines: &[&str; 51] = if fold { &FOLD_QUIPS } else { &QUIPS };
    // a different order for each film: start from the name, step by a stride the count shares no factor with
    let seed = name.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    t(lines[(seed % lines.len() + slot * 7) % lines.len()]).replace("{clips}", &clips.to_string())
}

/// The ready summary split in two: `door.fcproj ready` over
/// `49 clips · loaded in 34.0 s · longest frame 129 ms`. The one line stays for the log and the
/// status bar.
fn ready_lines(text: &str) -> (String, String) {
    match text.split_once(": ") {
        Some((head, rest)) => (head.to_string(), rest.replace(", ", " · ")),
        None => (text.to_string(), String::new()),
    }
}

/// `m:ss` for the load's clock.
fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Where a film's open stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing to work on yet: a worker asks the drive what the open will ask.
    Opening,
    /// The timeline is there; media, waveforms and thumbnails load.
    Loading,
    /// All of it is in.
    Ready,
}

/// Everything the splash (`hyprcut_fold`) says about the load, in words.
#[derive(Clone, Debug)]
pub struct OpenView {
    /// When the open was asked for (egui time, seconds): one load, one splash.
    pub started: f64,
    pub stage: Stage,
    /// `opening door.fcproj`, `loading door.fcproj · 41 %`, `door.fcproj ready`.
    pub title: String,
    /// What loads and how many of how many, or the ready facts.
    pub detail: String,
    /// The flavour line (Jesper's lines, or the Tokigami ones), or "folded. your turn." when ready.
    pub quip: String,
    /// How far, 0 to 1; None while the worker has not counted its work yet.
    pub fraction: Option<f32>,
    /// How long the load has run, or took: `0:34`.
    pub time: String,
}

impl OpenView {
    /// What a screen reader and the automation read (`hyprcut.load`): the lines in order, then the
    /// time. Starts with the title, so loadbench's `opening`/`loading`/`ready`/`%` match keeps working.
    pub fn label(&self) -> String {
        let mut label = self.title.clone();
        for part in [&self.detail, &self.quip, &self.time].into_iter().filter(|s| !s.is_empty()) {
            label.push_str(": ");
            label.push_str(part);
        }
        label
    }
}

/// The load now, in words, for the splash; None when nothing loads (or the ready line has had
/// its few seconds). Follows the load one step, as the status line does.
pub fn open_view(app: &mut FilmcraftApp, now: f64) -> Option<OpenView> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    let state = shown(app, now)?;
    let (name, started, done_at, idle_since) = with(|t| t.load.as_ref().map(|l| (l.name.clone(), l.started, l.done.as_ref().map(|d| d.1), l.idle_since)))?;
    let (stage, title, detail, fraction) = match &state {
        Shown::Opening(title, text, frac) => (Stage::Opening, title.clone(), text.clone(), *frac),
        Shown::Loading(title, detail, frac, percent) => (Stage::Loading, format!("{title} · {percent} %"), detail.clone(), Some(*frac)),
        Shown::Ready(text) => {
            let (head, rest) = ready_lines(text);
            (Stage::Ready, head, rest, Some(1.0))
        }
    };
    let quip = match &state {
        Shown::Opening(..) => {
            // the media the worker has counted so far stands in for the clips ("{clips} clips. …")
            let counted = with(|t| t.load.as_ref().and_then(|l| l.pending.as_ref()).map(|p| p.progress.total.load(Ordering::Relaxed))).unwrap_or(0);
            quip(now - started, &name, counted, 0)
        }
        Shown::Loading(_, _, _, percent) => quip(now - started, &name, work(app).clips, *percent),
        Shown::Ready(_) => t(if crate::hyprcut_look::tokigami() { YOUR_FOLD } else { YOUR_TURN }).to_string(),
    };
    let took = done_at.map_or(now, |_| idle_since.unwrap_or(now));
    Some(OpenView { started, stage, title, detail, quip, fraction, time: clock(took - started) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn the_loading_line_changes_every_few_seconds_and_names_the_clip_count() {
        let q = |t: f64| quip_in(false, t, "door.fcproj", 502, 40);
        assert_eq!(q(4.0), q(7.9));
        assert_ne!(q(4.0), q(8.1));
        let all: Vec<String> = (0..QUIPS.len()).map(|n| q(100.0 + n as f64 * 4.0)).collect();
        assert!(all.iter().any(|l| l.contains("502 clips")));
        assert!(all.iter().all(|l| !l.contains('{')));
        // every line gets its turn before one repeats
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), QUIPS.len());
        // the film's own data
        for fold in [false, true] {
            let quip = |t, n, c, p| quip_in(fold, t, n, c, p);
            assert!(quip(0.0, "full-cabin-draft2.fcproj", 502, 5).starts_with("draft2."));
            assert!(quip(0.0, "cabin_final_v7.fcproj", 9, 5).starts_with("final_v7."));
            assert!(quip(0.0, "cabin-final.fcproj", 9, 5).starts_with("final."));
            assert_ne!(quip(31.0, "door.fcproj", 9, 40), quip(61.0, "door.fcproj", 9, 40));
        }
        assert!(quip_in(false, 12.0, "door.fcproj", 9, 99).contains("difficult percent"));
    }

    #[test]
    fn the_tokigami_lines_are_their_own_and_each_gets_its_turn() {
        let all: Vec<String> = (0..FOLD_QUIPS.len()).map(|n| quip_in(true, 100.0 + n as f64 * 4.0, "door.fcproj", 502, 40)).collect();
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), FOLD_QUIPS.len());
        assert!(all.iter().any(|l| l.contains("502 clips")));
        assert!(all.iter().all(|l| !l.contains('{') && !l.contains('\u{2014}')));
        assert!(FOLD_QUIPS.iter().all(|f| !QUIPS.contains(f)));
    }

    #[test]
    fn data_folder_is_our_own() {
        assert_eq!(data_dir_from(Some("/x/share".into()), Some("/home/j".into())), Some(PathBuf::from("/x/share/tokigami")));
        assert_eq!(data_dir_from(None, Some("/home/j".into())), Some(PathBuf::from("/home/j/.local/share/tokigami")));
        assert_eq!(data_dir_from(Some("relative".into()), Some("/home/j".into())), Some(PathBuf::from("/home/j/.local/share/tokigami")));
        assert_eq!(data_dir_from(None, None), None);
        assert!(!data_dir_from(None, Some("/home/j".into())).unwrap().ends_with("filmcraft"));
    }

    #[test]
    fn loading_line_says_what_and_how_far() {
        let w = Work {
            clips: 48,
            media_done: 40,
            media_total: 48,
            media_running: true,
            frames_outstanding: 36,
            waveforms_done: 3,
            waveforms_running: 45,
            ..Default::default()
        };
        assert_eq!(loading_text("door.fcproj", &w, 48), "loading door.fcproj: 48 clips: media 40/48 · waveforms 3/48 · thumbnails 12/48");
        assert!(busy(&w));
        let idle = Work { clips: 1, ..Default::default() };
        assert_eq!(loading_text("a.fcproj", &idle, 0), "loading a.fcproj: 1 clip");
        assert!(!busy(&idle));
    }

    #[test]
    fn the_percent_counts_everything_asked_for_and_ends_at_all_of_it() {
        let none = Work::default();
        assert_eq!(fraction(&none, 0), 0.0);
        let half = Work { media_done: 50, media_total: 100, ..Default::default() };
        let more = Work { media_done: 80, media_total: 100, waveforms_done: 10, waveforms_running: 10, ..Default::default() };
        let all = Work { media_done: 100, media_total: 100, waveforms_done: 20, ..Default::default() };
        assert!(fraction(&half, 0) > fraction(&none, 0));
        assert!(fraction(&more, 0) > fraction(&half, 0));
        assert_eq!(fraction(&all, 30), 1.0);
        assert!(!busy(&all));
        // 964 of 965 is not "100 %" while the last waveform is still being drawn
        assert!(percent(0.9996, true) < 100);
        assert_eq!(percent(1.0, false), 100);
    }

    #[test]
    fn the_opening_card_counts_the_media_the_worker_has_found() {
        let p = prefetch::Progress::default();
        assert_eq!(opening_text(&p).1, None, "reading the project file is not counted");
        p.stage.store(prefetch::STAGE_CHECK, Ordering::Relaxed);
        p.total.store(502, Ordering::Relaxed);
        p.done.store(251, Ordering::Relaxed);
        let (text, frac) = opening_text(&p);
        assert_eq!(text, "finding media 251/502");
        assert!(frac.is_some_and(|f| f > 0.4 && f < 0.6));
    }

    #[test]
    fn the_seal_is_red_around_a_cut_out_kanji() {
        let cells = seal_cells();
        let red = cells.iter().flatten().filter(|c| **c).count();
        assert!(red > SEAL_CELLS * SEAL_CELLS / 2 && red < SEAL_CELLS * SEAL_CELLS, "mostly red, with the kanji cut out: {red}");
        // the margin around the kanji is red on every side
        assert!(cells[0].iter().all(|c| *c) && cells[SEAL_CELLS - 1].iter().all(|c| *c));
        assert!(cells.iter().all(|row| row[0] && row[SEAL_CELLS - 1]));
        // inside 日: its frame is cut out and its windows stay red
        assert!(!cells[8][4] && cells[16][12] && !cells[32][4] && cells[36][12]);
    }

    #[test]
    fn the_name_is_tokigami() {
        assert_eq!(NAME, "Tokigami");
        assert_eq!(file_name("/home/j/door.fcproj"), "door.fcproj");
    }

    #[test]
    fn the_ready_splash_keeps_every_fact_of_the_ready_line() {
        let line = "door.fcproj ready: 49 clips, loaded in 34.0 s, longest frame 129 ms";
        let (head, rest) = ready_lines(line);
        assert!(head.contains("door.fcproj") && head.contains("ready"));
        for fact in ["49 clips", "34.0 s", "129 ms"] {
            assert!(rest.contains(fact), "{fact} is lost from {rest:?}");
        }
    }
}
