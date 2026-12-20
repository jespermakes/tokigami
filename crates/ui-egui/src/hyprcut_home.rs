//! Tokigami's Start page (Jesper Makes fork, spec 1.6, plan step 3 part B): the splash as its hero
//! (the red seal, TOKIGAMI, 時を折る fold time, a video editor for Omarchy, tokigami.org),
//! the drop box with the four ways to start (new film from footage, new film, open a film, from
//! premiere), the recent films as picture tiles right under it, and under them the making of a film
//! (record, vo cut, rough cut, the editor, the agent: `hyprcut_workflow`), folded to one row once
//! there are films (`hyprcut_start`). It takes the place of Home and the stock Import page when the
//! skin is on; its tab is called Start.
//!
//! A tile's picture is one frame of the film, made once by `filmcraft-cli` beside the app (headless,
//! about a second) and kept in the cache folder; it is made again when the project file is newer.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::json;

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// Recent films shown: two rows of four on a wide window.
const TILES: usize = 8;
/// Where in the film the picture is taken: far enough in to be past a black first frame.
const POSTER_AT_TICKS: i64 = 3 * 254_016_000_000;

enum Poster {
    /// The picture is being made or read.
    Pending,
    Ready(egui::TextureHandle),
    /// No picture could be made (the film is gone, or it has no frame there).
    None,
}

/// Pictures by project path, and the ones a worker has finished but the UI has not taken yet.
static POSTERS: Mutex<Option<HashMap<String, Poster>>> = Mutex::new(None);
static DONE: Mutex<Vec<(String, Option<egui::ColorImage>)>> = Mutex::new(Vec::new());

fn cache_dir() -> Option<PathBuf> {
    filmcraft_engine::hyprcut_data::cache().map(|d| d.join("posters"))
}

/// The cache file for a project: its path, hashed, so two films with one name do not share it.
/// FNV-1a, the same in every build (the std hasher may change between builds, leaving every old
/// picture behind and making all of them again, SP-10).
fn poster_file(dir: &Path, project: &str) -> PathBuf {
    dir.join(format!("{:016x}.png", crate::hyprcut_disk_cache::fnv(project.as_bytes())))
}

/// Pictures kept in the cache folder: the newest this many, a few weeks of films.
const POSTERS_KEPT: usize = 64;

/// Removes all but the `keep` most recently made pictures in `dir`. Runs on the poster worker.
fn evict_posters(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if all.len() <= keep {
        return;
    }
    all.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, path) in all.into_iter().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// When each recent film was saved, asked on a worker and kept: the films are on network drives,
/// and asking the drive in the frame froze the window on a cold drive (one stat per tile per
/// frame). `None` inside: the file is not there.
static SAVED: Mutex<Option<HashMap<String, Saved>>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Saved {
    /// The last answer; `None` until the first one is in.
    answer: Option<Option<std::time::SystemTime>>,
    asked: std::time::Instant,
    asking: bool,
}

/// How long an answer is good for before the drive is asked again (a film saved meanwhile).
const SAVED_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// A stat that has not come back in this long is on a hung drive: its worker is left to it and
/// a new one asks about the other films (SP-10).
const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The films waiting for their stat, and the one worker asking (SP-10: it was a thread per film
/// per ten seconds, and a hung drive kept a film "asking" for good).
#[derive(Default)]
struct Asking {
    queue: VecDeque<String>,
    /// The live worker's number; 0 when none runs.
    worker: u64,
    last_worker: u64,
    /// The film the live worker is asking about, since when.
    current: Option<(String, std::time::Instant)>,
}

static ASKING: Mutex<Option<Asking>> = Mutex::new(None);

/// Puts `project` in line for its stat and makes sure a worker asks. `saved` is the caller's
/// locked [`SAVED`] map: a film whose worker hung is marked not asking there.
fn ask(saved: &mut HashMap<String, Saved>, ctx: &egui::Context, project: &str) {
    let Ok(mut guard) = ASKING.lock() else { return };
    let a = guard.get_or_insert_with(Asking::default);
    if !a.queue.iter().any(|q| q == project) {
        a.queue.push_back(project.to_string());
    }
    let hung = a.current.as_ref().is_some_and(|(_, since)| since.elapsed() > ASK_TIMEOUT);
    if a.worker != 0 && !hung {
        return;
    }
    if let Some((stuck, _)) = a.current.take()
        && let Some(e) = saved.get_mut(&stuck)
    {
        e.asking = false; // asked again once its answer is stale; its old worker still answers if the drive wakes
    }
    a.last_worker += 1;
    let id = a.last_worker;
    a.worker = id;
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-recent".into()).spawn(move || ask_worker(id, &ctx));
    if spawned.is_err() {
        a.worker = 0;
    }
}

/// Asks the drive about the films in line, one at a time, until none is left or a newer worker
/// took over from it.
fn ask_worker(id: u64, ctx: &egui::Context) {
    loop {
        let next = ASKING.lock().ok().and_then(|mut g| {
            let a = g.get_or_insert_with(Asking::default);
            if a.worker != id {
                return None;
            }
            let next = a.queue.pop_front();
            a.current = next.clone().map(|p| (p, std::time::Instant::now()));
            if next.is_none() {
                a.worker = 0;
            }
            next
        });
        let Some(project) = next else { return };
        let answer = modified(Path::new(&project));
        if let Ok(mut guard) = SAVED.lock()
            && let Some(e) = guard.get_or_insert_with(HashMap::new).get_mut(&project)
        {
            e.answer = Some(answer);
            e.asking = false;
        }
        if let Ok(mut g) = ASKING.lock()
            && let Some(a) = g.as_mut()
            && a.worker == id
        {
            a.current = None;
        }
        ctx.request_repaint();
    }
}

/// When `project` was saved: `None` while the first answer is on its way, `Some(None)` when the
/// file is not there. Never touches the drive on the calling thread.
fn saved_at(ctx: &egui::Context, project: &str) -> Option<Option<std::time::SystemTime>> {
    let mut guard = SAVED.lock().ok()?;
    let map = guard.get_or_insert_with(HashMap::new);
    let now = std::time::Instant::now();
    let entry = map.entry(project.to_string()).or_insert(Saved { answer: None, asked: now, asking: false });
    let stale = entry.answer.is_none() || now.duration_since(entry.asked) > SAVED_FOR;
    if stale && !entry.asking {
        entry.asking = true;
        entry.asked = now;
        ask(map, ctx, project);
    } else if entry.asking && now.duration_since(entry.asked) > ASK_TIMEOUT {
        ask(map, ctx, project); // its worker may hang: let a new one take the line
    }
    map.get(project).and_then(|e| e.answer)
}

/// Make (when missing or older than the film) and read one film's picture. Runs on a worker.
fn make_poster(project: &str) -> Option<egui::ColorImage> {
    let dir = cache_dir()?;
    let file = poster_file(&dir, project);
    let fresh = match (modified(&file), modified(Path::new(project))) {
        (Some(pic), Some(film)) => pic >= film,
        _ => false,
    };
    if !fresh {
        std::fs::create_dir_all(&dir).ok()?;
        let cli = std::env::current_exe().ok()?.with_file_name("filmcraft-cli");
        let export = |time: Option<i64>| {
            let mut params = json!({"path": file, "format": "png"});
            if let Some(t) = time {
                params["time"] = json!(t);
            }
            std::process::Command::new(&cli)
                .args(["--compact", "--project", project, "exec", "file.exportFrame"])
                .arg(params.to_string())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        // a film shorter than three seconds: its first frame
        if !export(Some(POSTER_AT_TICKS)) && !export(None) {
            return None;
        }
        evict_posters(&dir, POSTERS_KEPT);
    }
    let img = image::open(&file).ok()?.thumbnail(640, 640).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Films waiting for their picture, made one at a time by one worker: each is a whole
/// `filmcraft-cli` that opens the film and draws a frame, and eight of them at once on a first
/// launch held a four-core laptop for a minute.
static POSTER_QUEUE: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static POSTER_WORKER: AtomicBool = AtomicBool::new(false);

/// Put `project` in line for its picture and start the worker when none runs. False when no
/// worker could be started.
fn queue_poster(ctx: &egui::Context, project: &str) -> bool {
    let Ok(mut queue) = POSTER_QUEUE.lock() else { return false };
    queue.push_back(project.to_string());
    if POSTER_WORKER.swap(true, Ordering::AcqRel) {
        return true;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-poster".into()).spawn(move || {
        loop {
            let next = POSTER_QUEUE.lock().ok().and_then(|mut q| {
                let next = q.pop_front();
                if next.is_none() {
                    // cleared under the lock, so a film queued now starts a new worker
                    POSTER_WORKER.store(false, Ordering::Release);
                }
                next
            });
            let Some(project) = next else { break };
            let img = make_poster(&project);
            if let Ok(mut done) = DONE.lock() {
                done.push((project, img));
            }
            ctx.request_repaint();
        }
    });
    if spawned.is_err() {
        POSTER_WORKER.store(false, Ordering::Release);
        queue.pop_back();
        return false;
    }
    true
}

/// The picture for `project`, starting the work the first time it is asked for.
fn poster(ctx: &egui::Context, project: &str) -> Option<egui::TextureHandle> {
    let mut guard = POSTERS.lock().ok()?;
    let map = guard.get_or_insert_with(HashMap::new);
    if let Ok(mut done) = DONE.lock() {
        for (path, img) in done.drain(..) {
            let p = img.map_or(Poster::None, |i| Poster::Ready(ctx.load_texture(format!("hyprcut-poster:{path}"), i, egui::TextureOptions::LINEAR)));
            map.insert(path, p);
        }
    }
    match map.get(project) {
        Some(Poster::Ready(t)) => Some(t.clone()),
        Some(Poster::Pending | Poster::None) => None,
        None => {
            map.insert(project.to_string(), Poster::Pending);
            if !queue_poster(ctx, project) {
                map.insert(project.to_string(), Poster::None);
            }
            None
        }
    }
}

/// "today", "yesterday", "5 days ago", "3 weeks ago", "4 months ago": how long since the film was saved.
pub fn ago(secs: u64) -> String {
    let days = secs / 86_400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=13 => format!("{days} days ago"),
        14..=59 => format!("{} weeks ago", days / 7),
        _ => format!("{} months ago", days / 30),
    }
}

/// A section title drawn into its line: `── recent films ───────`.
pub(crate) fn section(p: &egui::Painter, left: egui::Pos2, right: f32, title: &str, pal: crate::hyprcut::Palette) {
    let g = p.layout_no_wrap(title.to_string(), Tokens::ui(12.0), pal.dim);
    let (w, h) = (g.size().x, g.size().y);
    p.line_segment([left, pos2(left.x + 14.0, left.y)], Stroke::new(1.0, pal.raise));
    p.galley(pos2(left.x + 22.0, left.y - h / 2.0), g, pal.dim);
    p.line_segment([pos2(left.x + 30.0 + w, left.y), pos2(right, left.y)], Stroke::new(1.0, pal.raise));
}

/// Open a recent film as Home's stock list does: ask about unsaved changes first, then go to Edit.
pub(crate) fn open_recent(app: &mut FilmcraftApp, ctx: &egui::Context, path: &str) {
    if crate::panels::save_prompts::ask_before_open(app, ctx, path, true, Vec::new()).is_some() {
        // the unsaved-changes question opens the film and goes to Edit after it
    } else if crate::menus::invoke(app, ctx, "file.open", json!({"path": path})).is_ok() {
        app.ui.mode = crate::state::Mode::Edit;
    }
}

/// Start hook: move an older build's folders, then take our own data folder, unless one was
/// `given` on the command line.
pub fn claim_data_dir(given: Option<&std::path::Path>) {
    crate::hyprcut_brand::claim_data_dir(given);
}

/// After a recovered film is opened from the start screen: go to the editor, so the film is seen.
/// Stock stays on the page it was on.
pub(crate) fn show_film(app: &mut FilmcraftApp) {
    if crate::hyprcut::enabled() && matches!(app.ui.mode, crate::state::Mode::Home | crate::state::Mode::Import) {
        app.ui.mode = crate::state::Mode::Edit;
    }
}

/// Room the credit takes under the page's last row.
const CREDIT_ROOM: f32 = 70.0;

/// Start, in `rect`. On a window too low for the page (a 1280x800 laptop with the steps open) it
/// scrolls, so the steps and the credit never run under the status bar or over each other. The
/// layout stays the one the window's own height gives; only what is past its foot scrolls into
/// view. The page's height is the one it drew last frame.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let tall_id = egui::Id::unique("hc-home-height");
    let need = ui.ctx().data(|d| d.get_temp::<f32>(tall_id)).unwrap_or(0.0);
    let view = rect.height();
    let used = if need > view + 0.5 {
        let mut used = need;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            egui::ScrollArea::vertical().id_salt("hc-home-scroll").auto_shrink([false, false]).show(ui, |ui| {
                let (inner, _) = ui.allocate_exact_size(vec2(ui.available_width(), need), Sense::hover());
                // as a list does: the parts name what of them is in view, and those out of view nothing
                used = crate::hyprcut_access::in_view(rect, || page(app, ui, inner, view));
            });
        });
        used
    } else {
        page(app, ui, rect, view)
    };
    ui.ctx().data_mut(|d| d.insert_temp(tall_id, used));
}

/// Draws the page in `rect`, laid out for a window `view` points tall; returns the height it needs.
fn page(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, view: f32) -> f32 {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 0.0, pal.desk);
    let cx = rect.center().x;
    // the big hero needs the room the films would get on a laptop
    let tall = view >= 1180.0;

    // ---- the hero: the seal, TOKIGAMI, 時を折る fold time, who it is for and who made it
    let seal = if tall { 128.0 } else { 92.0 };
    let mut y = rect.min.y + if tall { 64.0 } else { 36.0 };
    // behind the seal, folded space: the paper turned in on itself toward the mark
    let hero = pos2(cx, y + seal / 2.0);
    crate::hyprcut_look::folded_space(&p, hero, view.min(rect.width()) * 0.40, seal * 0.72);
    // one long crease across the page, as a sheet folded once and opened again
    let crease = [pos2(rect.min.x, rect.min.y + view * 0.82), pos2(rect.max.x, rect.min.y + view * 0.05)];
    p.line_segment(crease, Stroke::new(1.0, pal.accent.gamma_multiply(0.22)));
    p.line_segment([crease[0] + vec2(0.0, 2.0), crease[1] + vec2(0.0, 2.0)], Stroke::new(1.0, pal.text.gamma_multiply(0.05)));
    crate::hyprcut_brand::paint_mark(&p, pos2(cx - seal / 2.0, y), seal);
    y += seal + if tall { 44.0 } else { 30.0 };
    let word = egui::FontId::new(if tall { 44.0 } else { 34.0 }, egui::FontFamily::Name("semibold".into()));
    let gap = if tall { 26.0 } else { 20.0 };
    let ww = crate::hyprcut_look::spaced_width(&ctx, "TOKIGAMI", &word, gap);

    crate::hyprcut_look::spaced(&p, pos2(cx - ww / 2.0, y), "TOKIGAMI", word, pal.text, gap);
    y += if tall { 50.0 } else { 40.0 };
    let tag_font = egui::FontId::monospace(15.0);
    let jh = 22.0;
    let tw = crate::hyprcut_look::spaced_width(&ctx, crate::hyprcut_look::TAG, &tag_font, 5.0);
    let line = crate::hyprcut_look::tag_jp_width(jh) + 16.0 + tw;
    let jw = crate::hyprcut_look::paint_tag_jp(&p, pos2(cx - line / 2.0, y), jh, pal.accent);
    crate::hyprcut_look::spaced(&p, pos2(cx - line / 2.0 + jw + 16.0, y), crate::hyprcut_look::TAG, tag_font, pal.accent, 5.0);
    y += 34.0;
    let by = format!("{}  ·  {}", crate::hyprcut_look::OMARCHY_LINE, crate::hyprcut_look::MADE_BY);
    p.text(pos2(cx, y), Align2::CENTER_CENTER, by, Tokens::ui(13.5), pal.dim);
    y += if tall { 46.0 } else { 32.0 };

    // ---- the drop box: drop footage anywhere, or one of the four ways to start
    let width = (rect.width() - 120.0).clamp(320.0, 1180.0);
    let drop = Rect::from_min_size(pos2(cx - width / 2.0, y), vec2(width, if tall { 160.0 } else { 120.0 }));
    let typing = (ctx.memory(|m| m.focused().is_some()) && !crate::hyprcut_workflow::owns_focus(&ctx) && !crate::hyprcut_start::owns_focus(&ctx))
        || app.ui.clip_dialog.is_some();
    let over = ui.interact(drop, egui::Id::unique("hc-home-drop"), Sense::click());
    // what dropping (or a click on the box) does: footage goes into the open film, or starts one
    let film = app.project_open();
    // name the film it goes into: from Start the open film sits behind this page, out of sight
    let drop_line = match (film, app.session.path.as_deref().and_then(|p| Path::new(p).file_stem())) {
        (true, Some(name)) => tlf!("drop footage here to add it to {film}", film = name.to_string_lossy()),
        (true, None) => tl!("drop footage here to add it to the open film (not saved yet)").to_string(),
        (false, _) => tl!("drop footage here to start a film").to_string(),
    };
    app.auto.add("home.drop", drop, &drop_line);
    p.rect_filled(drop, 0.0, pal.tile);
    let edge = if over.hovered() { pal.accent } else { pal.sel };
    let corners =
        [drop.left_top(), drop.right_top() - vec2(26.0, 0.0), drop.right_top() + vec2(0.0, 26.0), drop.right_bottom(), drop.left_bottom(), drop.left_top()];
    p.extend(egui::Shape::dashed_line(&corners, Stroke::new(1.5, edge), 7.0, 5.0));
    // the folded corner, as a sheet of washi turned down
    p.add(egui::Shape::convex_polygon(
        vec![drop.right_top() - vec2(26.0, 0.0), drop.right_top() + vec2(0.0, 26.0), drop.right_top() + vec2(-26.0, 26.0)],
        pal.accent,
        Stroke::NONE,
    ));
    let arrow_y = drop.min.y + drop.height() * 0.24;
    p.text(pos2(cx, arrow_y), Align2::CENTER_CENTER, "↓", Tokens::ui(20.0), pal.accent);
    p.text(pos2(cx, drop.min.y + drop.height() * 0.46), Align2::CENTER_CENTER, drop_line, Tokens::ui(22.0), pal.text);
    let actions = [
        (if film { tl!("add footage") } else { tl!("new film from footage") }, "i", egui::Key::I, "file.import"),
        (tl!("new film"), "n", egui::Key::N, "file.newProject"),
        (tl!("open a film"), "o", egui::Key::O, "file.open"),
        (tl!("from premiere"), "p", egui::Key::P, filmcraft_engine::hyprcut_start::FROM_PREMIERE),
    ];
    let chip_font = Tokens::ui(13.5);
    let widths: Vec<f32> =
        actions.iter().map(|(label, ..)| 30.0 + ctx.fonts_mut(|f| f.layout_no_wrap(label.to_string(), chip_font.clone(), pal.text).size().x) + 18.0).collect();
    let total = widths.iter().sum::<f32>() + 24.0 * (actions.len() as f32 - 1.0);
    let mut x = cx - total / 2.0;
    let chip_y = drop.min.y + drop.height() * 0.74;
    let mut clicked_chip = false;
    for ((label, key, egui_key, cmd), w) in actions.into_iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, chip_y - 15.0), vec2(w, 30.0));
        let resp = ui.interact(r, egui::Id::unique(("hc-home", cmd)), Sense::click());
        app.auto.add(&format!("home.{cmd}"), r, label);
        if resp.hovered() {
            p.rect_filled(r, 0.0, pal.raise);
        }
        let kr = Rect::from_center_size(pos2(r.min.x + 13.0, r.center().y), vec2(20.0, 20.0));
        p.rect_stroke(kr, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
        p.text(kr.center(), Align2::CENTER_CENTER, key, Tokens::ui(12.0), pal.accent);
        p.text(pos2(kr.max.x + 9.0, r.center().y), Align2::LEFT_CENTER, label, chip_font.clone(), if resp.hovered() { pal.text } else { pal.soft });
        let pressed = !typing && ctx.input_mut(|inp| inp.consume_key(egui::Modifiers::NONE, egui_key));
        if resp.clicked() || pressed {
            clicked_chip |= resp.clicked();
            if crate::menus::invoke(app, &ctx, cmd, json!({})).is_ok() && cmd == "file.newProject" {
                app.ui.mode = crate::state::Mode::Edit;
            }
        }
        x += w + 24.0;
    }
    if over.clicked() && !clicked_chip {
        let _ = crate::menus::invoke(app, &ctx, "file.import", json!({}));
    }

    // ---- the recent films, right under the drop box and as wide as it; the making steps after
    // them, folded to one row (open, they take the room of the films' lower rows)
    let steps_open = crate::hyprcut_start::open(app);
    let steps_room = if steps_open { STEPS_H + crate::hyprcut_workflow::card_room() } else { 0.0 } + 28.0 + 18.0;
    let main = Rect::from_min_max(pos2(drop.min.x, drop.max.y + 26.0), pos2(drop.max.x, rect.min.y + view - CREDIT_ROOM - steps_room));
    let mut end = drop.max.y;
    if main.width() >= 120.0 {
        // the open "show how" card of vo cut or rough cut takes the films' room (Esc gives it back)
        let films_end = if steps_open && crate::hyprcut_workflow::card_room() > 0.0 { drop.max.y + 8.0 } else { recent_films(app, ui, &p, main) };
        end = crate::hyprcut_start::fold_row(app, ui, &p, drop.min.x, drop.max.x, films_end + 18.0, typing);
        if steps_open {
            end = crate::hyprcut_workflow::show(app, ui, &p, drop.min.x, drop.max.x, end + 10.0, typing);
        }
    }

    // ---- the credit, small, bottom left (the licence wants it findable), under the last row
    let foot = (rect.min.y + view).max(end + CREDIT_ROOM);
    let version = format!("Tokigami alpha {}", filmcraft_time::hyprcut_app::VERSION);
    let [fork, licence] = crate::hyprcut_names::CREDIT_LINES;
    for (dy, line) in [(-58.0, version.as_str()), (-40.0, fork), (-22.0, licence)] {
        let at = pos2(rect.min.x + 28.0, foot + dy);
        let r = p.text(at, Align2::LEFT_CENTER, line, Tokens::ui(11.0), pal.dim);
        app.auto.add(&format!("home.credit.{}", -dy as i32), r, line);
        if line == licence {
            crate::hyprcut_people::credit_links(app, ui, &p, pos2(r.max.x + 10.0, at.y)); // credits: no name, the site and the people
        }
    }
    foot - rect.min.y
}

/// The making steps, open, as tall as `hyprcut_workflow::show` draws them on a laptop: the room
/// the films leave for them.
const STEPS_H: f32 = 250.0;

/// The recent films as picture tiles in `main`; returns where the last row ends.
fn recent_films(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, main: Rect) -> f32 {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    section(p, pos2(main.min.x, main.min.y + 8.0), main.max.x, tl!("recent films"), pal);
    let paths: Vec<String> = app.session.prefs.general.recent_projects.iter().take(TILES).cloned().collect();
    if paths.is_empty() {
        p.text(
            main.min + vec2(0.0, 44.0),
            Align2::LEFT_CENTER,
            tl!("No films yet. Drop footage above, or press n for a new film."),
            Tokens::ui(13.0),
            pal.soft,
        );
        return main.min.y + 60.0;
    }
    let gap = 22.0;
    let cols = ((main.width() + gap) / (240.0 + gap)).floor().clamp(1.0, 5.0);
    let tw = ((main.width() + gap) / cols - gap).min(420.0);
    // a lower picture rather than no row at all: the first row always fits above the credit
    let th = (tw * 9.0 / 16.0).min(main.height() - 32.0 - 46.0).max(60.0);
    let row_h = th + 58.0;
    let now = std::time::SystemTime::now();
    let mut open = None;
    let mut end = main.min.y + 32.0;
    for (i, path) in paths.iter().enumerate() {
        let (col, row) = ((i as f32) % cols, (i as f32 / cols).floor());
        let pic = Rect::from_min_size(main.min + vec2(col * (tw + gap), 32.0 + row * row_h), vec2(tw, th));
        let tile = Rect::from_min_max(pic.min, pic.max + vec2(0.0, 46.0));
        // the first row always shows whole (its pictures are as low as they go); later rows only if they fit
        if tile.max.y > main.max.y + 1.0 && row > 0.0 {
            break;
        }
        end = end.max(tile.max.y);
        let name = Path::new(path).file_stem().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        // asked on a worker; until the first answer the tile is shown as there
        let known = saved_at(&ctx, path);
        let (saved, missing) = (known.flatten(), known == Some(None));
        let resp = ui.interact(tile, egui::Id::unique(("hc-home-recent", i)), Sense::click()).on_hover_text(path.as_str());
        app.auto.add(&format!("home.recent.{i}"), tile, &name);
        p.rect_filled(pic, 0.0, Color32::BLACK);
        match saved.and_then(|_| poster(&ctx, path)) {
            Some(tex) => {
                // the whole frame, centred: a portrait short keeps its shape on a 16:9 tile
                let s = tex.size_vec2();
                let k = (pic.width() / s.x).min(pic.height() / s.y);
                let at = Rect::from_center_size(pic.center(), s * k);
                p.image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let note = if missing { "file not found" } else { "" };
                p.text(pic.center(), Align2::CENTER_CENTER, note, Tokens::ui(12.0), pal.dim);
            }
        }
        let edge = if resp.hovered() { Stroke::new(2.0, pal.accent) } else { Stroke::new(1.0, pal.raise) };
        p.rect_stroke(pic, 0.0, edge, StrokeKind::Outside);
        let text = if missing { pal.dim } else { pal.text };
        p.with_clip_rect(tile).text(pos2(pic.min.x, pic.max.y + 16.0), Align2::LEFT_CENTER, &name, Tokens::ui(13.5), text);
        let when = saved.and_then(|t| now.duration_since(t).ok()).map(|d| ago(d.as_secs()));
        let folder = Path::new(path).parent().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let sub = when.map_or(folder.clone(), |w| format!("{w} · {folder}"));
        p.with_clip_rect(tile).text(pos2(pic.min.x, pic.max.y + 35.0), Align2::LEFT_CENTER, sub, Tokens::ui(11.5), pal.dim);
        if resp.clicked() && !missing {
            open = Some(path.clone());
        }
    }
    if let Some(path) = open {
        open_recent(app, &ctx, &path);
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_poster_names_are_the_same_in_every_build() {
        // FNV-1a of the path: a value fixed by the algorithm, not by the std hasher of this build
        let name = poster_file(Path::new("/c"), "/a/door.fcproj");
        assert_eq!(name, Path::new("/c").join(format!("{:016x}.png", crate::hyprcut_disk_cache::fnv(b"/a/door.fcproj"))));
    }

    #[test]
    fn hyprcut_the_poster_folder_keeps_only_the_newest() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let t0 = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        for i in 0..10u64 {
            let f = tmp.path().join(format!("{i}.png"));
            std::fs::write(&f, b"png").expect("write");
            std::fs::File::open(&f).and_then(|h| h.set_modified(t0 + std::time::Duration::from_secs(i))).expect("time");
        }
        std::fs::write(tmp.path().join("notes.txt"), b"x").expect("write");
        evict_posters(tmp.path(), 4);
        let mut left: Vec<String> = std::fs::read_dir(tmp.path()).expect("dir").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["6.png", "7.png", "8.png", "9.png", "notes.txt"], "the newest four pictures stay, other files are not touched");
    }

    #[test]
    fn hyprcut_a_hung_recent_check_does_not_stop_the_others() {
        let ctx = egui::Context::default();
        let film = "/nonexistent/hyprcut-test/hung.tokigami";
        // a worker that has been stuck on a stat for longer than the timeout
        if let Ok(mut g) = ASKING.lock() {
            let a = g.get_or_insert_with(Asking::default);
            a.last_worker += 1;
            a.worker = a.last_worker;
            a.current = Some(("/mnt/hung/drive.tokigami".into(), std::time::Instant::now() - ASK_TIMEOUT * 2));
        }
        let t0 = std::time::Instant::now();
        while saved_at(&ctx, film).is_none() {
            assert!(t0.elapsed() < std::time::Duration::from_secs(10), "a new worker answers");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(saved_at(&ctx, film), Some(None), "the file is not there");
    }

    #[test]
    fn films_with_one_name_in_two_folders_get_their_own_picture() {
        let dir = Path::new("/cache");
        assert_ne!(poster_file(dir, "/a/door.fcproj"), poster_file(dir, "/b/door.fcproj"));
        assert_eq!(poster_file(dir, "/a/door.fcproj"), poster_file(dir, "/a/door.fcproj"));
    }

    #[test]
    fn how_long_ago_reads_in_words() {
        assert_eq!(ago(3_600), "today");
        assert_eq!(ago(86_400), "yesterday");
        assert_eq!(ago(5 * 86_400), "5 days ago");
        assert_eq!(ago(21 * 86_400), "3 weeks ago");
        assert_eq!(ago(120 * 86_400), "4 months ago");
    }
}
