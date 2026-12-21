//! The busy seal (Jesper Makes fork, 17 Dec 2026): while Tokigami works, the red 時 seal moves,
//! the way a spinning watch or a ring told you an old Mac or Windows was busy. Jesper picked seven
//! from two lab sheets (`design/tokigami-logo/busy.html`, `busy2.html`; the videos are
//! `out/busy-sheet.mp4` and `out/busy2-sheet.mp4`): Crease, Writing, Edge run, Hourglass (sheet
//! one), Write then flood, Snake, Skyline (sheet two). Each is the seal's own 56-cell grid,
//! recoloured cell by cell, so it is pixel true at every size.
//!
//! - When: a film opens, a one-click job runs (the work card), or an export runs. A busy spell
//!   starts each animation at its own beginning; mixed (the default) gives each spell the next one.
//! - Where: the seal in the top bar, the seal on the work card, the seal on the splash, and a
//!   small seal beside the pointer while it is over the window.
//! - The setting: command `hyprcut.busySeal` (`{"seal":"mixed"|"crease"|…}`, the next one without
//!   it; `{"pointer":false}` keeps the pointer plain; `{"show":5}` plays it for five seconds), View ▸
//!   Busy Seal, Ctrl+Alt+Shift+B. Kept in `tokigami-busy-seal` in the data folder, the way the look is.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use egui::{Color32, Pos2, Rect, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut_brand::{SEAL_CELLS as N, SEAL_RED};

/// The command id (registered in the engine, `filmcraft_engine::hyprcut_busy`).
pub const COMMAND: &str = filmcraft_engine::hyprcut_busy::BUSY_SEAL;
/// The file in the data folder that keeps the setting.
const FILE: &str = filmcraft_engine::hyprcut_settings::BUSY_SEAL;
/// The pointer's seal, in points, and where it sits from the pointer's tip.
const POINTER_SEAL: f32 = 20.0;
const POINTER_AT: egui::Vec2 = vec2(16.0, 18.0);

/// The seven animations, in the order of the lab sheets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// A crease runs corner to corner and folds the red under, then back.
    Crease,
    /// 時 writes itself into the seal stroke by stroke, in its real order.
    Writing,
    /// A light runs round the seal's edge.
    EdgeRun,
    /// The red drains from the top half into the bottom, then the seal turns over.
    Hourglass,
    /// 時 is written in red on an empty square, then red floods in and the kanji becomes the cut.
    WriteFlood,
    /// One red line snakes back and forth until the seal is full, then its tail follows it out.
    Snake,
    /// Every column fills from the bottom at its own speed.
    Skyline,
}

impl Busy {
    pub const ALL: [Busy; 7] = [Busy::Crease, Busy::Writing, Busy::EdgeRun, Busy::Hourglass, Busy::WriteFlood, Busy::Snake, Busy::Skyline];

    pub fn key(self) -> &'static str {
        match self {
            Busy::Crease => "crease",
            Busy::Writing => "writing",
            Busy::EdgeRun => "edge",
            Busy::Hourglass => "hourglass",
            Busy::WriteFlood => "flood",
            Busy::Snake => "snake",
            Busy::Skyline => "skyline",
        }
    }

    /// One loop, seconds.
    fn period(self) -> f64 {
        match self {
            Busy::Crease | Busy::EdgeRun => 1.6,
            _ => 3.2,
        }
    }
}

/// Mixed (each busy spell the next one) or always the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Mixed,
    One(Busy),
}

impl Choice {
    pub fn key(self) -> &'static str {
        match self {
            Choice::Mixed => "mixed",
            Choice::One(b) => b.key(),
        }
    }

    pub fn parse(s: &str) -> Option<Choice> {
        let s = s.trim().to_lowercase();
        if matches!(s.as_str(), "mixed" | "mix" | "all") {
            return Some(Choice::Mixed);
        }
        let s = match s.as_str() {
            "edge run" | "edgerun" => "edge",
            "write then flood" | "write, then flood" => "flood",
            other => other,
        };
        Busy::ALL.into_iter().find(|b| b.key() == s).map(Choice::One)
    }

    /// The next choice in the command's round: mixed, then each one, then mixed again.
    fn next(self) -> Choice {
        match self {
            Choice::Mixed => Choice::One(Busy::ALL[0]),
            Choice::One(b) => match Busy::ALL.iter().position(|x| *x == b) {
                Some(i) if i + 1 < Busy::ALL.len() => Choice::One(Busy::ALL[i + 1]),
                _ => Choice::Mixed,
            },
        }
    }
}

struct State {
    choice: Choice,
    pointer: bool,
    dir: Option<PathBuf>,
    /// The busy spell running now: when it started and which animation it plays.
    spell: Option<(f64, Busy)>,
    /// How many spells there have been, for mixed.
    spells: usize,
    /// `{"show": s}` asked for a spell until this time; NaN-free, NEG_INFINITY when not.
    show_until: f64,
    /// `{"show": s}` came in and waits for the next frame's clock.
    show_for: Option<f64>,
}

static STATE: Mutex<State> =
    Mutex::new(State { choice: Choice::Mixed, pointer: true, dir: None, spell: None, spells: 0, show_until: f64::NEG_INFINITY, show_for: None });

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().ok().map(|mut s| f(&mut s))
}

/// Read the setting kept in the data folder `dir` (once, at start; `hyprcut_place::apply_defaults`).
/// The file holds the choice and, on a second line, `pointer off` when the pointer stays plain.
pub fn load_from(dir: &Path) {
    let kept = filmcraft_engine::hyprcut_settings::read_text(dir, FILE);
    let mut lines = kept.lines();
    let choice = lines.next().and_then(Choice::parse).unwrap_or(Choice::Mixed);
    let pointer = !lines.any(|l| l.trim() == "pointer off");
    with(|s| {
        s.choice = choice;
        s.pointer = pointer;
        s.dir = Some(dir.to_path_buf());
    });
}

fn keep(s: &State) {
    if let Some(dir) = &s.dir {
        let text = format!("{}\n{}\n", s.choice.key(), if s.pointer { "pointer on" } else { "pointer off" });
        filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), text.into_bytes());
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.busySeal` picks the animation, the pointer's seal, or
/// plays it now. Other ids are not ours.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    let seal = params.get("seal").and_then(Value::as_str);
    let want = match seal.map(|s| (s, Choice::parse(s))) {
        Some((_, Some(c))) => Some(c),
        Some((s, None)) => {
            let names: Vec<&str> = std::iter::once("mixed").chain(Busy::ALL.iter().map(|b| b.key())).collect();
            return Some(Err(tlf!("No busy seal called {name}: {names}.", name = s, names = names.join(", "))));
        }
        None => None,
    };
    let pointer = params.get("pointer").and_then(Value::as_bool);
    let show = params.get("show").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0).map(|s| s.min(60.0));
    // with nothing asked, the command steps to the next choice, so the key goes round them all
    let step = want.is_none() && pointer.is_none() && show.is_none();
    let (choice, pointer) = with(|s| {
        if let Some(c) = want {
            s.choice = c;
        } else if step {
            s.choice = s.choice.next();
        }
        if let Some(p) = pointer {
            s.pointer = p;
        }
        if want.is_some() || pointer.is_some() || step {
            keep(s);
            // a new choice shows on the next spell; a spell running now starts over in it
            s.spell = None;
        }
        if show.is_some() {
            s.show_for = show;
        }
        (s.choice, s.pointer)
    })?;
    if want.is_some() || step {
        app.status(match choice {
            Choice::Mixed => tl!("The busy seal: a different one each time").to_string(),
            Choice::One(b) => tlf!("The busy seal: {name}", name = b.key()),
        });
    }
    Some(Ok(json!({"seal": choice.key(), "pointer": pointer, "showing": show})))
}

/// What the app is busy with now, if anything: a film opening, a work card job, an export.
fn working(app: &FilmcraftApp) -> bool {
    crate::hyprcut_brand::loading() || crate::hyprcut_work::running() || crate::hyprcut_fix_card::running() || crate::jobs::running_export(app).is_some()
}

/// Hook, once a frame (`app/frame.rs`): start or end the busy spell, keep the seal moving, and
/// put the small seal beside the pointer.
pub fn tick(app: &FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let busy = working(app);
    let Some((spell, pointer)) = with(|s| {
        if let Some(d) = s.show_for.take() {
            s.show_until = now + d;
        }
        let on = busy || now < s.show_until;
        match (on, s.spell) {
            (true, None) => {
                let b = match s.choice {
                    Choice::One(b) => b,
                    Choice::Mixed => Busy::ALL[s.spells % Busy::ALL.len()],
                };
                s.spells += 1;
                s.spell = Some((now, b));
            }
            (false, Some(_)) => s.spell = None,
            _ => {}
        }
        (s.spell, s.pointer)
    }) else {
        return;
    };
    let Some((started, b)) = spell else {
        return;
    };
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    // only over the editor itself: over a card, a menu or a tooltip the seal would sit on their
    // words (it covered "clips" on the fix card), and a card shows its own seal at work
    if pointer && let Some(at) = ctx.pointer_hover_pos().filter(|at| over_the_editor(ctx, *at)) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("hyprcut-busy-pointer")));
        paint(&painter, at + POINTER_AT, POINTER_SEAL, b, now - started);
    }
}

/// True when `at` is over the editor's own panels and windows, not over something drawn on top of
/// them (a card, a popup, a tooltip, which are Foreground and up).
fn over_the_editor(ctx: &egui::Context, at: Pos2) -> bool {
    ctx.layer_id_at(at).is_none_or(|l| l.order < egui::Order::Foreground)
}

/// The busy spell running now: its animation and how far into it (seconds). None when idle.
pub fn now(ctx: &egui::Context) -> Option<(Busy, f64)> {
    let t = ctx.input(|i| i.time);
    with(|s| s.spell.map(|(started, b)| (b, t - started))).flatten()
}

/// Hook for every place the seal sits: the busy seal while Tokigami works, the still one otherwise.
pub fn paint_mark(painter: &egui::Painter, min: Pos2, side: f32) {
    match now(painter.ctx()) {
        Some((b, t)) => paint(painter, min, side, b, t),
        None => crate::hyprcut_brand::paint_mark(painter, min, side),
    }
}

// ------------------------------------------------------------------ the animations

const UNDER: Color32 = Color32::from_rgb(0x9e, 0x38, 0x25);
const LIT: Color32 = Color32::from_rgb(0xff, 0x8a, 0x70);
const GLOW: Color32 = Color32::from_rgb(0xff, 0xd6, 0xc4);
/// The empty seal: a thin red outline, so the square never goes away.
const OUT: Color32 = Color32::from_rgba_unmultiplied_const(0xff, 0x5a, 0x3c, 97);
/// The outline's width, in cells.
const BORDER: usize = 2;

/// Which stroke of 時 cut each cell (0: none, the cell is red), and each stroke's place in the
/// real stroke order: 日 the frame, then 土 (top bar, post, base), then 寸 (bar, post, hook, dot).
fn strokes() -> &'static [[u8; N]; N] {
    static S: std::sync::OnceLock<[[u8; N]; N]> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let red = crate::hyprcut_brand::seal_cells();
        let mut s = [[0u8; N]; N];
        for (i, r) in crate::hyprcut_brand::SEAL_INK.iter().enumerate() {
            let (x0, y0, x1, y1) = ink_cells(*r);
            for (y, row) in s.iter_mut().enumerate().take(y1).skip(y0) {
                for (x, c) in row.iter_mut().enumerate().take(x1).skip(x0) {
                    if !red[y][x] {
                        *c = i as u8 + 1;
                    }
                }
            }
        }
        s
    })
}

/// A stroke's rectangle on the seal's grid (the SVG's 64 grid, less its 4 margin).
fn ink_cells((x0, y0, x1, y1): (u8, u8, u8, u8)) -> (usize, usize, usize, usize) {
    let c = |v: u8| usize::from(v.saturating_sub(4)).min(N);
    (c(x0), c(y0), c(x1), c(y1))
}

/// Stroke (1 to 8, as `SEAL_INK` lists them) to its place in the writing order.
const ORDER: [usize; 8] = [0, 2, 1, 3, 5, 4, 6, 7];

/// How far along its own stroke a cell lies, 0 to 1, in the stroke's long direction.
fn along(stroke: usize, x: usize, y: usize) -> f32 {
    let (x0, y0, x1, y1) = ink_cells(crate::hyprcut_brand::SEAL_INK[stroke - 1]);
    if x1 - x0 >= y1 - y0 { (x - x0) as f32 / (x1 - x0) as f32 } else { (y - y0) as f32 / (y1 - y0) as f32 }
}

/// Written up to `at` strokes: 0 not yet, 1 written, 2 the brush tip.
fn written(x: usize, y: usize, at: f32) -> u8 {
    let s = usize::from(strokes()[y][x]);
    if s == 0 {
        return 0;
    }
    let a = at - ORDER[s - 1] as f32;
    let al = along(s, x, y);
    if a >= al + 0.001 { if a < al + 0.15 { 2 } else { 1 } } else { 0 }
}

fn hash(x: f32, y: f32) -> f32 {
    let v = ((x * 127.1 + y * 311.7).sin() * 43758.547).fract();
    if v < 0.0 { v + 1.0 } else { v }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn on_edge(x: usize, y: usize) -> bool {
    x.min(y).min(N - 1 - x).min(N - 1 - y) < BORDER
}

fn ease(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Fill by `order` (0 to 1 per cell) over the first 45 % of the loop, hold, then empty: backing
/// out, or with `fifo` eating from where it began. The thin outline stays when empty.
fn fill(red: bool, x: usize, y: usize, p: f32, order: f32, fifo: bool, lead: f32) -> Option<Color32> {
    let (mut lo, mut hi) = (0.0, 1.0);
    if p < 0.45 {
        hi = p / 0.45;
    } else if p >= 0.6 {
        if fifo {
            lo = (p - 0.6) / 0.4;
        } else {
            hi = 1.0 - (p - 0.6) / 0.4;
        }
    }
    if red && order < hi && order >= lo {
        return Some(if p < 0.45 && order > hi - lead { LIT } else { SEAL_RED });
    }
    (red && on_edge(x, y)).then_some(OUT)
}

/// The colour of cell `x, y` of the seal `t` seconds into animation `b`. None: nothing there, what
/// is behind shows (the cut kanji, or the part not filled yet).
fn shade(b: Busy, red: bool, x: usize, y: usize, t: f64) -> Option<Color32> {
    let p = (t / b.period()).fract() as f32;
    let cycle = (t / b.period()).floor() as i64;
    let n = N as f32;
    let (fx, fy) = (x as f32, y as f32);
    match b {
        Busy::Crease => {
            if !red {
                return None;
            }
            let crease = -0.15 + p * 2.3;
            let diag = (fx + fy) / n;
            if (diag - crease).abs() < 0.05 {
                return Some(LIT);
            }
            Some(if (diag < crease) == (cycle % 2 == 0) { UNDER } else { SEAL_RED })
        }
        Busy::Writing => {
            let s = usize::from(strokes()[y][x]);
            if s == 0 {
                return Some(SEAL_RED);
            }
            let p = p * 1.25;
            if p > 1.0 {
                return None;
            }
            let at = p * 8.0 - ORDER[s - 1] as f32;
            let al = along(s, x, y);
            if at >= al + 0.001 {
                return None;
            }
            Some(if at > al - 0.12 && at > 0.0 { LIT } else { SEAL_RED })
        }
        Busy::EdgeRun => {
            if !red {
                return None;
            }
            if x.min(y).min(N - 1 - x).min(N - 1 - y) > 2 {
                return Some(SEAL_RED);
            }
            let s = if y <= 2 {
                fx
            } else if x >= N - 3 {
                n + fy
            } else if y >= N - 3 {
                3.0 * n - fx
            } else {
                4.0 * n - fy
            } / (4.0 * n);
            let d = (p - s).rem_euclid(1.0);
            Some(if d < 0.3 { mix(SEAL_RED, GLOW, (1.0 - d / 0.3).powi(2)) } else { SEAL_RED })
        }
        Busy::Hourglass => {
            if !red {
                return None;
            }
            let q = (p / 0.82).min(1.0);
            let h = n / 2.0;
            if fy < h {
                return Some(if fy < q * h { UNDER } else { SEAL_RED });
            }
            let level = n - q * h;
            if (fx - n / 2.0 + 0.5).abs() < 1.0 && q < 1.0 && fy < level {
                return Some(LIT);
            }
            Some(if fy >= level { SEAL_RED } else { UNDER })
        }
        Busy::WriteFlood => {
            if p < 0.4 {
                return match written(x, y, p / 0.4 * 8.0) {
                    2 => Some(LIT),
                    1 => Some(SEAL_RED),
                    _ => on_edge(x, y).then_some(OUT),
                };
            }
            let level = if p < 0.7 { (p - 0.4) / 0.3 } else { 1.0 };
            let e = x.min(y).min(N - 1 - x).min(N - 1 - y) as f32 / (n / 2.0);
            if !red {
                // the kanji stays red until the flood reaches it, then it is the cut
                return (e >= level * 1.05).then_some(SEAL_RED);
            }
            if p > 0.85 {
                let a = 1.0 - (p - 0.85) / 0.15;
                let a = if on_edge(x, y) { a.max(0.38) } else { a };
                return (e < level).then(|| SEAL_RED.gamma_multiply(a));
            }
            if e < level {
                return Some(if p < 0.7 && e > level - 0.05 { LIT } else { SEAL_RED });
            }
            on_edge(x, y).then_some(OUT)
        }
        Busy::Snake => {
            let along = if y % 2 == 1 { N - 1 - x } else { x };
            let order = (y * N + along) as f32 / (N * N) as f32;
            fill(red, x, y, p, order, true, 0.012)
        }
        Busy::Skyline => {
            let order = ((n - 1.0 - fy) / n) * (0.55 + 0.45 * hash(fx * 7.3, 1.7));
            fill(red, x, y, p, order, false, 0.04)
        }
    }
}

/// Draw the seal at work: animation `b`, `t` seconds in, `side` points square with its top left
/// at `min`. One mesh; cells of one colour side by side are one rect, so no seams.
pub fn paint(painter: &egui::Painter, min: Pos2, side: f32, b: Busy, t: f64) {
    if crate::hyprcut_fold_look::paint_mark(painter, min, side, Some(t)) {
        return; // the fold-time look trial moves its own mark
    }
    let u = side / N as f32;
    let red = crate::hyprcut_brand::seal_cells();
    let mut mesh = egui::Mesh::default();
    for (y, row) in red.iter().enumerate() {
        let mut x = 0;
        while x < N {
            let Some(colour) = shade(b, row[x], x, y, t) else {
                x += 1;
                continue;
            };
            let from = x;
            while x < N && shade(b, row[x], x, y, t) == Some(colour) {
                x += 1;
            }
            let r = Rect::from_min_max(pos2(min.x + from as f32 * u, min.y + y as f32 * u), pos2(min.x + x as f32 * u, min.y + (y + 1) as f32 * u));
            mesh.add_colored_rect(r, colour);
        }
    }
    if b == Busy::Hourglass {
        // the glass turns over once the sand has run
        let p = (t / b.period()).fract() as f32;
        if p >= 0.82 {
            let turn = ease((p - 0.82) / 0.18) * std::f32::consts::PI;
            mesh.rotate(egui::emath::Rot2::from_angle(turn), min + vec2(side / 2.0, side / 2.0));
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pointer's seal keeps off a card drawn over the editor (it once sat on the fix card's
    /// "clips"), and still shows over the editor itself.
    #[test]
    fn the_pointer_seal_keeps_off_a_card() {
        let ctx = egui::Context::default();
        let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
        for _ in 0..2 {
            ctx.run_ui(input(), |ui| {
                ui.allocate_space(ui.available_size());
                egui::Area::new(egui::Id::unique("card")).order(egui::Order::Foreground).fixed_pos(Pos2::new(200.0, 200.0)).show(ui.ctx(), |ui| {
                    ui.allocate_space(vec2(300.0, 150.0));
                });
            })
            .textures_delta
            .clear();
        }
        assert!(!over_the_editor(&ctx, Pos2::new(300.0, 260.0)), "over the card");
        assert!(over_the_editor(&ctx, Pos2::new(60.0, 60.0)), "over the editor");
    }

    /// How many cells show red, of the seal at animation `b`, `t` seconds in.
    fn reds(b: Busy, t: f64) -> usize {
        let red = crate::hyprcut_brand::seal_cells();
        let mut n = 0;
        for (y, row) in red.iter().enumerate() {
            for (x, r) in row.iter().enumerate() {
                if shade(b, *r, x, y, t) == Some(SEAL_RED) {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn the_filling_ones_start_near_empty_fill_up_and_empty_again() {
        for b in [Busy::WriteFlood, Busy::Snake, Busy::Skyline] {
            let start = reds(b, 0.0);
            let full = reds(b, b.period() * 0.62);
            let end = reds(b, b.period() * 0.999);
            assert!(full > start * 4, "{b:?} fills: {start} then {full}");
            assert!(end < full / 4, "{b:?} empties: {full} then {end}");
        }
    }

    #[test]
    fn writing_ends_with_the_whole_kanji_cut_and_begins_with_none() {
        let red = crate::hyprcut_brand::seal_cells();
        let cut = |t: f64| {
            red.iter()
                .enumerate()
                .flat_map(|(y, row)| row.iter().enumerate().map(move |(x, r)| (x, y, *r)))
                .filter(|&(x, y, r)| !r && shade(Busy::Writing, r, x, y, t).is_none())
                .count()
        };
        let kanji = red.iter().flatten().filter(|r| !**r).count();
        assert_eq!(cut(0.0), 0, "a blank seal first");
        assert_eq!(cut(Busy::Writing.period() * 0.85), kanji, "the whole kanji at the end");
    }

    #[test]
    fn the_command_round_goes_through_every_one_and_back_to_mixed() {
        let mut c = Choice::Mixed;
        let mut seen = vec![];
        for _ in 0..Busy::ALL.len() {
            c = c.next();
            seen.push(c);
        }
        assert_eq!(seen.len(), 7);
        assert!(Busy::ALL.iter().all(|b| seen.contains(&Choice::One(*b))));
        assert_eq!(c.next(), Choice::Mixed);
        for b in Busy::ALL {
            assert_eq!(Choice::parse(b.key()), Some(Choice::One(b)), "{b:?} reads back");
        }
    }
}
