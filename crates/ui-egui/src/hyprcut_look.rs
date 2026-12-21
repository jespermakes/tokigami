//! Tokigami's look (plan step 3, Jesper 16 Dec 2026): granite, warm paper text and the seal's
//! vermilion, on every page, whatever the Omarchy theme is. The other look follows the Omarchy
//! theme as Hyprcut always did, with the seal still red.
//!
//! - The switch: command `hyprcut.look` (`{"look":"tokigami"|"omarchy"}`, switches without it),
//!   View ▸ Tokigami Look, Ctrl+Alt+Shift+T. Kept in `hyprcut-look` in the data folder (a local
//!   disk, read once at start). A new data folder opens in Tokigami.
//! - The colours: [`crate::hyprcut::palette`] gives [`crate::hyprcut::Palette::GRANITE`] in this
//!   look, so every panel, the dock and craft's theme follow from one place (AGENTS rule 14).
//!   The timeline's clip colours are its scheme's (`hyprcut_tl_scheme.rs`).
//! - The words: the top bar's tag line and "a video editor for Omarchy", the key bar's page badge
//!   and "tokigami.org" ([`topbar_tag`], [`topbar_end`], [`key_bar_badge`], [`key_bar_end`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use egui::{Color32, FontFamily, FontId, Rect, Stroke, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::Mode;

/// The command id (registered in the engine, `filmcraft_engine::hyprcut_look`).
pub const COMMAND: &str = filmcraft_engine::hyprcut_look::LOOK;
/// The file in the data folder that keeps the look.
const FILE: &str = filmcraft_engine::hyprcut_settings::LOOK;
/// The tag line: 時を折る, "fold time".
pub const TAG_JP: &str = "時を折る";
pub const TAG: &str = "fold time";
pub const OMARCHY_LINE: &str = "a video editor for Omarchy";
pub const MADE_BY: &str = "tokigami.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Tokigami,
    Omarchy,
}

impl Look {
    pub fn key(self) -> &'static str {
        match self {
            Look::Tokigami => "tokigami",
            Look::Omarchy => "omarchy",
        }
    }

    pub fn parse(s: &str) -> Option<Look> {
        match s.trim().to_lowercase().as_str() {
            "tokigami" | "granite" => Some(Look::Tokigami),
            "omarchy" | "follow omarchy" => Some(Look::Omarchy),
            _ => None,
        }
    }
}

/// 0: Tokigami (the default), 1: Omarchy.
static LOOK: AtomicU8 = AtomicU8::new(0);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn look() -> Look {
    if LOOK.load(Ordering::Relaxed) == 1 { Look::Omarchy } else { Look::Tokigami }
}

/// True when the skin is on and the look is Tokigami's.
pub fn tokigami() -> bool {
    crate::hyprcut::enabled() && look() == Look::Tokigami
}

fn store(l: Look) {
    LOOK.store(if l == Look::Omarchy { 1 } else { 0 }, Ordering::Relaxed);
}

/// Read the look kept in the data folder `dir` (once, at start; `hyprcut_place::apply_defaults`).
/// No file, or one that says nothing we know: Tokigami.
pub fn load_from(dir: &Path) {
    let kept = Look::parse(&filmcraft_engine::hyprcut_settings::read_text(dir, FILE));
    store(kept.unwrap_or(Look::Tokigami));
    crate::hyprcut_tl_scheme::load_from(dir);
    if let Ok(mut d) = DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
}

/// Use `l` from now on and keep it for the next start.
pub fn set(l: Look) {
    store(l);
    let dir = DIR.lock().ok().and_then(|d| d.clone());
    if let Some(dir) = dir {
        filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), format!("{}\n", l.key()).into_bytes());
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.look` sets or switches the look. Other ids are not ours.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    let want = match params.get("look").and_then(Value::as_str) {
        Some(s) => match Look::parse(s) {
            Some(l) => l,
            None => return Some(Err(tlf!("No look called {name}: tokigami or omarchy.", name = s))),
        },
        None if look() == Look::Tokigami => Look::Omarchy,
        None => Look::Tokigami,
    };
    set(want);
    app.status(match want {
        Look::Tokigami => tl!("The Tokigami look").to_string(),
        Look::Omarchy => tl!("The Omarchy theme's colours").to_string(),
    });
    Some(Ok(json!({"look": want.key()})))
}

// ------------------------------------------------------------------ top bar and key bar

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Text spaced out letter by letter, as the mock-up's TOKIGAMI. Returns where it ends.
pub fn spaced(painter: &egui::Painter, left_center: egui::Pos2, text: &str, font: FontId, color: Color32, gap: f32) -> f32 {
    let mut x = left_center.x;
    for ch in text.chars() {
        let g = painter.layout_no_wrap(ch.to_string(), font.clone(), color);
        let size = g.size();
        painter.galley(pos2(x, left_center.y - size.y / 2.0), g, color);
        x += size.x + gap;
    }
    x - gap
}

/// 時を折る as a picture (`design/tokigami-logo/jp/make_tag.py`): width and height as two
/// little-endian u16, then one coverage byte per pixel. The app carries it, so the tag line never
/// needs a Japanese font on the machine (Jesper, 16 Dec 2026).
const TAG_JP_ALPHA: &[u8] = include_bytes!("../../../design/tokigami-logo/jp/tag-jp.alpha");

thread_local! {
    static TAG_TEXTURE: std::cell::RefCell<Option<egui::TextureHandle>> = const { std::cell::RefCell::new(None) };
}

/// The picture's pixels: white, its coverage as alpha. `None` if the bytes do not add up.
fn tag_image() -> Option<egui::ColorImage> {
    let (head, body) = TAG_JP_ALPHA.split_at_checked(4)?;
    let w = usize::from(u16::from_le_bytes([head[0], head[1]]));
    let h = usize::from(u16::from_le_bytes([head[2], head[3]]));
    (body.len() == w * h && w > 0).then(|| egui::ColorImage::new([w, h], body.iter().map(|&a| Color32::from_rgba_premultiplied(a, a, a, a)).collect()))
}

/// Draw 時を折る `height` points tall in `color`, left edge at `left_center`. Returns its width.
pub fn paint_tag_jp(painter: &egui::Painter, left_center: egui::Pos2, height: f32, color: Color32) -> f32 {
    let Some(tex) = TAG_TEXTURE.with(|t| {
        t.borrow_mut()
            .get_or_insert_with(|| painter.ctx().load_texture("tokigami-tag-jp", tag_image().unwrap_or_default(), egui::TextureOptions::LINEAR))
            .clone()
            .into()
    }) else {
        return 0.0;
    };
    let size = tex.size_vec2();
    if size.y <= 0.0 {
        return 0.0;
    }
    let w = size.x / size.y * height;
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - height / 2.0), vec2(w, height));
    painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
    w
}

/// The width [`paint_tag_jp`] takes at `height`.
pub fn tag_jp_width(height: f32) -> f32 {
    match TAG_JP_ALPHA {
        [a, b, c, d, ..] => f32::from(u16::from_le_bytes([*a, *b])) / f32::from(u16::from_le_bytes([*c, *d]).max(1)) * height,
        _ => 0.0,
    }
}

/// The width [`spaced`] takes.
pub fn spaced_width(ctx: &egui::Context, text: &str, font: &FontId, gap: f32) -> f32 {
    let n = text.chars().count() as f32;
    ctx.fonts_mut(|f| text.chars().map(|c| f.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x).sum::<f32>()) + gap * (n - 1.0).max(0.0)
}

/// The top bar's start in the Tokigami look: the seal, TOKIGAMI and 時を折る fold time in
/// vermilion. In the Omarchy look the seal and `tokigami` (`hyprcut_brand::topbar_mark`).
pub fn topbar_start(ui: &mut egui::Ui) -> bool {
    if !tokigami() {
        return false;
    }
    if crate::hyprcut_fold_look::topbar_start(ui) {
        return true;
    }
    let p = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let (seal, word_size, gap) = (22.0, 15.0, 5.0);
    let word_w = spaced_width(&ctx, "TOKIGAMI", &bold(word_size), gap);
    let jp = tag_jp_width(15.0);
    let tag_w = spaced_width(&ctx, TAG, &mono(11.5), 1.5);
    let width = 6.0 + seal + 14.0 + word_w + 18.0 + jp + 8.0 + tag_w + 14.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.available_height().max(seal)), egui::Sense::hover());
    let painter = ui.painter();
    let y = rect.center().y;
    crate::hyprcut_busy::paint_mark(painter, pos2(rect.min.x + 6.0, y - seal / 2.0), seal);
    let x = spaced(painter, pos2(rect.min.x + 6.0 + seal + 14.0, y), "TOKIGAMI", bold(word_size), p.text, gap);
    let jw = paint_tag_jp(painter, pos2(x + 18.0, y), 15.0, p.accent);
    spaced(painter, pos2(x + 18.0 + jw + 8.0, y), TAG, mono(11.5), p.accent, 1.5);
    true
}

/// The top bar's end, before the workspace switcher: "a video editor for Omarchy", quiet, in
/// the Tokigami look and only in a wide window. The test is the window's width, never the room
/// left in the bar: the bar sizes its end in one pass and places it in another, and a line shown
/// in one and not the other left its room empty, so the icons stood short of the edge (Jesper,
/// 17 Dec 2026).
pub fn topbar_end(ui: &mut egui::Ui) {
    if !tokigami() || ui.ctx().content_rect().width() < 1900.0 {
        return;
    }
    let p = crate::hyprcut::palette();
    let g = ui.painter().layout_no_wrap(OMARCHY_LINE.to_string(), mono(12.0), p.dim);
    let w = g.size().x + 18.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, ui.available_height().max(g.size().y)), egui::Sense::hover());
    let h = g.size().y;
    ui.painter().galley(pos2(rect.min.x + 4.0, rect.center().y - h / 2.0), g, p.dim);
}

/// The first page tab's name: Start with the skin on (Jesper: "it's not even the import page
/// anymore"), the stock name without it.
pub fn start_tab(stock: &'static str) -> &'static str {
    if crate::hyprcut::enabled() { tl!("Start") } else { stock }
}

/// The page the key bar's badge names: EDIT, COLOR, EXPORT, START.
pub fn key_bar_badge(app: &FilmcraftApp) -> Option<&'static str> {
    if !tokigami() {
        return None;
    }
    watch_saves(app);
    Some(match app.ui.mode {
        Mode::Edit if crate::hyprcut_record::on(app) => "RECORD",
        Mode::Edit if crate::hyprcut_color::on(app) => "COLOR",
        Mode::Edit => "EDIT",
        Mode::Export => "EXPORT",
        Mode::Home | Mode::Import => "START",
    })
}

/// How long the seal stays stamped in the key bar after a save, in seconds.
const STAMP_SECONDS: f64 = 1.8;

thread_local! {
    /// The film and its saved revision last frame, and when the seal was last stamped.
    static SAVES: std::cell::Cell<(u64, u64, f64)> = const { std::cell::Cell::new((0, 0, f64::NEG_INFINITY)) };
}

/// Stamp the seal when the open film is saved: its saved revision moved while it stayed the
/// same film. A film opened or made new is not a save. Memory only, no drive.
fn watch_saves(app: &FilmcraftApp) {
    let s = &app.session;
    let film = s.path.as_deref().map_or(0, |p| p.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b))));
    let (last_film, last_saved, at) = SAVES.with(std::cell::Cell::get);
    let now = app_time();
    let saved = film == last_film && s.saved_revision != last_saved && !s.is_dirty() && film != 0;
    SAVES.with(|c| c.set((film, s.saved_revision, if saved { now } else { at })));
}

fn app_time() -> f64 {
    STARTED.with(|t| t.elapsed().as_secs_f64())
}

thread_local! {
    static STARTED: std::time::Instant = std::time::Instant::now();
}

/// How far through its stamp the seal is: `None` when there is none to show.
fn stamp_phase() -> Option<f64> {
    let at = SAVES.with(std::cell::Cell::get).2;
    let t = (app_time() - at) / STAMP_SECONDS;
    (0.0..1.0).contains(&t).then_some(t)
}

/// Draw the badge at the start of the key bar as a small seal: the page's name cut into the
/// vermilion, a thin inner border as a hanko has, and after a save the 時 stamped beside it.
pub fn paint_badge(ui: &mut egui::Ui, badge: Option<&str>) {
    let Some(badge) = badge else { return };
    let p = crate::hyprcut::palette();
    let g = ui.painter().layout_no_wrap(badge.to_string(), bold(11.5), p.desk);
    let size = g.size() + vec2(18.0, 4.0);
    let stamp = stamp_phase();
    let extra = if stamp.is_some() { 96.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(size.x + 10.0 + extra, ui.available_height().max(size.y)), egui::Sense::hover());
    let r = Rect::from_center_size(pos2(rect.min.x + size.x / 2.0, rect.center().y), size);
    let painter = ui.painter();
    painter.rect_filled(r, 0.0, p.accent);
    painter.rect_stroke(r.shrink(2.0), 0.0, Stroke::new(1.0, p.desk.gamma_multiply(0.55)), egui::StrokeKind::Inside);
    painter.galley(r.min + vec2(9.0, 2.0), g, p.desk);
    if let Some(t) = stamp {
        // pressed down hard, then the ink fades: the 時 lands big and settles to its size
        let t = t as f32;
        let land = (1.0 - (t / 0.12).min(1.0)).powi(2);
        let side = (size.y + 2.0) * (1.0 + 0.6 * land);
        let fade = if t < 0.7 { 1.0 } else { 1.0 - (t - 0.7) / 0.3 };
        let at = pos2(r.max.x + 10.0 + (size.y + 2.0) / 2.0 - side / 2.0, rect.center().y - side / 2.0);
        crate::hyprcut_brand::paint_mark(painter, at, side);
        painter.text(
            pos2(r.max.x + 16.0 + size.y + 2.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            tl!("stamped"),
            mono(12.0),
            p.accent.gamma_multiply(fade),
        );
        ui.ctx().request_repaint();
    }
}

/// The key bar's end: "tokigami.org" (no person's name: they are in About, Jesper 19 Dec 2026).
pub fn key_bar_end(ui: &mut egui::Ui) {
    if !tokigami() {
        return;
    }
    let p = crate::hyprcut::palette();
    let g = ui.painter().layout_no_wrap(MADE_BY.to_string(), mono(12.0), p.text);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, ui.available_height().max(g.size().y)), egui::Sense::hover());
    let h = g.size().y;
    ui.painter().galley(pos2(rect.min.x + 7.0, rect.center().y - h / 2.0), g, p.text);
}

/// The vermilion outline of a selected clip in the Tokigami look.
pub fn selected_outline(painter: &egui::Painter, body: Rect) {
    if tokigami() {
        painter.rect_stroke(body, 0.0, Stroke::new(2.0, crate::hyprcut::palette().accent), egui::StrokeKind::Inside);
    }
}

// ------------------------------------------------------------------ paper

/// A folded-down corner at `corner` of a sheet: the triangle cut from the sheet in `under` (what
/// shows behind the paper), the flap turned over in `flap`. `dir` points into the sheet.
pub fn dog_ear(painter: &egui::Painter, corner: egui::Pos2, dir: egui::Vec2, size: f32, under: Color32, flap: Color32) {
    let a = corner + vec2(dir.x * size, 0.0);
    let b = corner + vec2(0.0, dir.y * size);
    painter.add(egui::Shape::convex_polygon(vec![corner, a, b], under, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![a, b, corner + dir * size], flap, Stroke::NONE));
}

/// Every panel's top-right corner turned down, like a page in a notebook (Tokigami look only).
pub fn panel_corner(ui: &egui::Ui, rect: Rect) {
    if !tokigami() || rect.width() < 60.0 || rect.height() < 40.0 {
        return;
    }
    let p = crate::hyprcut::palette();
    let painter = ui.painter().with_clip_rect(rect);
    dog_ear(&painter, rect.right_top(), vec2(-1.0, 1.0), 9.0, p.desk, p.sel);
}

/// A clip's cut, marked as a fold: its top-left corner turned down. Tokigami look only; on
/// clips too narrow to read it, nothing.
pub fn clip_fold(painter: &egui::Painter, body: Rect, body_fill: Color32) {
    if !tokigami() || body.width() < 14.0 || body.height() < 14.0 {
        return;
    }
    let p = crate::hyprcut::palette();
    let flap = mix(body_fill, p.text, 0.28);
    dog_ear(painter, body.left_top(), vec2(1.0, 1.0), 6.0, p.desk, flap);
}

/// The playhead as a crease (Tokigami look): a lit edge and a shadowed edge either side of the
/// vermilion fold, and under the time flag a small folded tab instead of a plain point.
pub fn playhead_crease(painter: &egui::Painter, x: f32, top: f32, bottom: f32, flag: Rect) -> bool {
    if !tokigami() {
        return false;
    }
    let p = crate::hyprcut::palette();
    let lit = mix(p.accent, p.text, 0.55);
    painter.rect_filled(Rect::from_min_max(pos2(x - 3.0, top), pos2(x - 1.0, bottom)), 0.0, p.desk.gamma_multiply(0.7));
    painter.rect_filled(Rect::from_min_max(pos2(x - 1.0, top), pos2(x, bottom)), 0.0, lit);
    painter.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 1.0, bottom)), 0.0, p.accent);
    painter.rect_filled(Rect::from_min_max(pos2(x + 1.0, top), pos2(x + 3.0, bottom)), 0.0, mix(p.accent, p.desk, 0.6).gamma_multiply(0.8));
    painter.rect_filled(flag, 0.0, p.accent);
    // the flag's corner turned down, and a fold tab hanging from it to the crease
    dog_ear(painter, flag.right_top(), vec2(-1.0, 1.0), 5.0, p.desk, lit);
    let tab = flag.max.y;
    painter.add(egui::Shape::convex_polygon(vec![pos2(x - 5.0, tab), pos2(x + 5.0, tab), pos2(x, tab + 6.0)], p.accent, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![pos2(x - 5.0, tab), pos2(x, tab), pos2(x, tab + 6.0)], lit, Stroke::NONE));
    true
}

/// `a` toward `b` by `t`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Folded space: squares nested and turned a little each step, like paper folded in on itself,
/// fading out from `center`; every ninth fold in vermilion. A few hundred line segments.
pub fn folded_space(painter: &egui::Painter, center: egui::Pos2, outer: f32, inner: f32) {
    let p = crate::hyprcut::palette();
    let steps = 46;
    // turning by `turn` while the square shrinks so its corners sit on the last one's sides
    let turn = 0.06f32;
    let shrink = 1.0 / (turn.cos() + turn.sin());
    let mut half = outer;
    let mut angle = 0.0f32;
    for k in 0..steps {
        if half < inner {
            break;
        }
        let fade = 1.0 - k as f32 / steps as f32;
        let vermilion = k % 9 == 4;
        let base = if vermilion { p.accent } else { crate::hyprcut::palette().blue };
        // faint at the rim, a little stronger toward the seal, so the mark sits in a vortex
        let near = 1.0 - fade;
        let color = base.gamma_multiply(if vermilion { 0.18 + 0.30 * near } else { 0.04 + 0.16 * near });
        let (s, c) = angle.sin_cos();
        let corner = |i: usize| {
            let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][i];
            center + vec2((x * c - y * s) * half, (x * s + y * c) * half)
        };
        let pts: Vec<egui::Pos2> = (0..5).map(|i| corner(i % 4)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(if vermilion { 1.4 } else { 1.0 }, color)));
        half *= shrink;
        angle += turn;
    }
}

/// An empty viewer: 時を折る and a quiet line where there would be nothing. `true` when drawn.
pub fn empty_viewer(ui: &mut egui::Ui, rect: Rect) -> bool {
    if !tokigami() || rect.width() < 160.0 || rect.height() < 90.0 {
        return false;
    }
    let p = crate::hyprcut::palette();
    let painter = ui.painter_at(rect);
    let c = rect.center();
    let h = (rect.height() * 0.09).clamp(14.0, 26.0);
    if crate::hyprcut_fold_look::kanji_tag() {
        let w = tag_jp_width(h);
        paint_tag_jp(&painter, pos2(c.x - w / 2.0, c.y - h * 0.6), h, p.accent.gamma_multiply(0.75));
    } else {
        crate::hyprcut_fold_look::empty_art(&painter, pos2(c.x, c.y - h * 0.9), (rect.width() * 0.3).clamp(120.0, 260.0));
    }
    painter.text(pos2(c.x, c.y + h * 0.7), egui::Align2::CENTER_CENTER, tl!("nothing to fold yet. put a clip here."), mono(12.0), p.dim);
    true
}

// ------------------------------------------------------------------ About

thread_local! {
    /// The framework's About (contributors and models) was asked for from the card.
    static STOCK_ABOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// About card: room between the people's lines.
const PEOPLE_STEP: f32 = 22.0;

/// Hook, `panels::about::show`: in the Tokigami look, About is a card (as
/// `design/tokigami-logo/out/editor/about.png`): the seal, TOKIGAMI, the tag line, the people
/// (`hyprcut_people`), the version and the credit. Its "credits" button opens the framework's About with the
/// contributors and models. `Some(open)` when the card drew; `None` leaves About to the framework.
pub fn about_card(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> Option<bool> {
    if !tokigami() || STOCK_ABOUT.with(std::cell::Cell::get) {
        return None;
    }
    let ctx = ui.ctx().clone();
    let p = crate::hyprcut::palette();
    let screen = ctx.content_rect();
    let mut open = !crate::hyprcut_widgets::escape_closes(&ctx);
    let card = Rect::from_center_size(
        screen.center(),
        vec2(
            560.0_f32.min(screen.width() - 40.0),
            (430.0 + crate::hyprcut_people::about_extra(PEOPLE_STEP) + if crate::hyprcut_fold_look::kanji_tag() { 0.0 } else { 24.0 })
                .min(screen.height() - 40.0),
        ),
    );
    egui::Area::new(egui::Id::unique("tokigami-about")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
        let veil = ui.allocate_rect(screen, egui::Sense::click());
        let painter = ui.painter();
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
        painter.rect_filled(card, 0.0, p.tile);
        painter.rect_stroke(card, 0.0, Stroke::new(1.0, p.sel), egui::StrokeKind::Inside);
        painter.rect_filled(Rect::from_min_size(card.min, vec2(card.width(), 3.0)), 0.0, p.accent);
        let cx = card.center().x;
        let mut y = card.min.y + 44.0;
        let seal = 104.0;
        crate::hyprcut_brand::paint_mark(painter, pos2(cx - seal / 2.0, y), seal);
        y += seal + 34.0;
        let word = bold(30.0);
        let gap = 14.0;
        let w = spaced_width(&ctx, "TOKIGAMI", &word, gap);
        spaced(painter, pos2(cx - w / 2.0, y), "TOKIGAMI", word, p.text, gap);
        y += 38.0;
        crate::hyprcut_fold_look::tag_line(painter, cx, y, 14.0, 19.0);
        y += 28.0;
        if !crate::hyprcut_fold_look::kanji_tag() {
            painter.text(pos2(cx, y), egui::Align2::CENTER_CENTER, crate::hyprcut_fold_look::MEANING, mono(12.0), p.dim);
            y += 24.0;
        }
        painter.text(pos2(cx, y), egui::Align2::CENTER_CENTER, OMARCHY_LINE, mono(13.5), p.dim);
        y += 30.0;
        painter.line_segment([pos2(card.min.x + 50.0, y), pos2(card.max.x - 50.0, y)], Stroke::new(1.0, p.sel));
        y += 28.0;
        y = crate::hyprcut_people::about_lines(painter, cx, y, PEOPLE_STEP, mono(14.0)); // credits: the people
        y += 30.0;
        let version = format!("{} {}", tl!("version"), filmcraft_time::hyprcut_app::VERSION);
        painter.text(pos2(cx, y), egui::Align2::CENTER_CENTER, version, mono(11.5), p.dim);
        y += 20.0;
        painter.text(pos2(cx, y), egui::Align2::CENTER_CENTER, crate::hyprcut_names::CREDIT, mono(11.0), p.dim);
        crate::hyprcut_site::about(app, ui, card); // SITE-1: the website
        // the two buttons in the card's top right: credits and close
        let close = Rect::from_min_size(pos2(card.max.x - 38.0, card.min.y + 12.0), vec2(26.0, 26.0));
        let credits = Rect::from_min_size(pos2(close.min.x - 84.0, close.min.y), vec2(76.0, 26.0));
        let c = ui.interact(close, egui::Id::unique("tokigami-about-close"), egui::Sense::click());
        let r = ui.interact(credits, egui::Id::unique("tokigami-about-credits"), egui::Sense::click());
        let painter = ui.painter();
        painter.text(close.center(), egui::Align2::CENTER_CENTER, "×", mono(18.0), if c.hovered() { p.text } else { p.dim });
        painter.text(credits.center(), egui::Align2::CENTER_CENTER, tl!("credits"), mono(12.0), if r.hovered() { p.text } else { p.dim });
        app.auto.add("about.close", close, tl!("Close"));
        app.auto.add("about.credits", credits, tl!("credits"));
        app.auto.add("about.card", card, &crate::hyprcut_names::shown_owned(tl!("About FilmCraft").to_string()));
        if c.clicked() || (veil.clicked() && !ui.ctx().pointer_interact_pos().is_some_and(|at| card.contains(at))) {
            open = false;
        }
        if r.clicked() {
            STOCK_ABOUT.with(|s| s.set(true));
        }
    });
    Some(open)
}

/// Hook, `panels::about::show`, after the framework's About: once it closes, the next About is the card again.
pub fn about_done(open: bool) {
    if !open {
        STOCK_ABOUT.with(|s| s.set(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_reads_back_what_was_kept_and_starts_as_tokigami() {
        assert_eq!(Look::parse("omarchy\n"), Some(Look::Omarchy));
        assert_eq!(Look::parse(" Tokigami "), Some(Look::Tokigami));
        assert_eq!(Look::parse(""), None, "an empty file is no choice: the default holds");
        for l in [Look::Tokigami, Look::Omarchy] {
            assert_eq!(Look::parse(l.key()), Some(l));
        }
        let dir = std::env::temp_dir().join(format!("hyprcut-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        load_from(&dir);
        assert_eq!(look(), Look::Tokigami, "a new data folder opens in Tokigami");
        set(Look::Omarchy);
        assert!(filmcraft_engine::hyprcut_settings::flush(std::time::Duration::from_secs(10)), "written on the writer, as quit waits for");
        store(Look::Tokigami);
        load_from(&dir);
        assert_eq!(look(), Look::Omarchy, "the choice is kept for the next start");
        set(Look::Tokigami);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
