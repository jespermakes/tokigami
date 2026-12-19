//! Hyprcut skin (Jesper Makes fork): the "Tiled" look on top of the stock theme tokens.
//!
//! In the Tokigami look (the default, `hyprcut_look.rs`) every colour is Tokigami's granite
//! ([`Palette::GRANITE`]). In the Omarchy look every colour comes from the active Omarchy theme
//! (`colors.toml` in `~/.local/state/omarchy/current/theme/`), falling back to the Ristretto values
//! where the file or a key is missing. The skin is off unless the app turns it on at start ([`enable`]), so the
//! library's own tests keep the stock themes.
//!
//! Since the upstream merge of 16 Dec 2026 the app's colours are craft's theme: the skin is a
//! library theme pinned to the palette ([`craft_root`], one hook in `framework.rs`). Our own panels
//! draw from [`Tokens`], a few named colours of the same palette.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Color32;

static ON: AtomicBool = AtomicBool::new(false);
static PALETTE: Mutex<Option<Palette>> = Mutex::new(None);
/// The worker that watches the Omarchy theme file, started once; it sets THEME_NEW on a change.
static THEME_WATCH: std::sync::OnceLock<()> = std::sync::OnceLock::new();
static THEME_NEW: AtomicBool = AtomicBool::new(false);

/// Turn the skin on (the desktop app does, unless `HYPRCUT_SKIN=off`).
pub fn enable() {
    if !filmcraft_time::hyprcut_app::fork_on() {
        return;
    }
    ON.store(true, Ordering::Relaxed);
    crate::hyprcut_load::warm_fonts();
    filmcraft_time::hyprcut_app::claim(); // files we write carry our name (hyprcut_names.rs)
}

/// Settings rows the schema flags as not wired that the app does read (checked 19 Dec 2026): they
/// stay shown under the skin. `audioHardware.defaultInput` is the microphone Record uses.
const WIRED_ANYWAY: &[&str] = &[
    "general.binsDoubleClick",
    "general.binsCmdDoubleClick",
    "general.binsOptDoubleClick",
    "audio.scrubAudio",
    "audio.maintainPitchShuttling",
    "audioHardware.defaultInput",
    "media.importImageSequences",
];

/// Whether the Settings window draws `field`: with the skin on, only rows that do something
/// (`docs/hyprcut/polish-2026-12-19.md` lists the hidden ones). Hidden rows keep their stored
/// values and their `prefs.set` keys. One hook, in `panels/settings.rs`.
pub fn setting_shown(field: &filmcraft_engine::settings::Field) -> bool {
    shows_setting(field, enabled())
}

fn shows_setting(field: &filmcraft_engine::settings::Field, skin: bool) -> bool {
    !skin || field.wired || WIRED_ANYWAY.contains(&field.key)
}

/// Work the desktop app hands in for after the first frame (`apps/filmcraft/src/main.rs`: warming
/// the hardware encoder probes). This crate stays OS-independent, so it holds a function, not the
/// platform crate.
static AFTER_FIRST_FRAME: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// The desktop app's hook: run `work` once, after the window's first frame (only with the skin on).
pub fn on_first_frame(work: fn()) {
    let _ = AFTER_FIRST_FRAME.set(work);
}

/// Hook, `hyprcut_brand::tick`, every frame: once the first frame is on screen, run the work the app
/// handed in ([`on_first_frame`]). The CLI hands in none.
pub fn after_first_frame(ctx: &egui::Context) {
    static RAN: std::sync::Once = std::sync::Once::new();
    if enabled()
        && ctx.cumulative_frame_nr() >= 1
        && let Some(work) = AFTER_FIRST_FRAME.get()
    {
        RAN.call_once(work);
    }
}

/// FilmCraft's demo project and demo footage have no place in Hyprcut: their menu items are left
/// out. The commands themselves stay (tests and the command line use them). With the skin off,
/// our tokigami.org rows leave Help to stock's own links.
pub fn hidden_command(id: &str) -> bool {
    (enabled() && matches!(id, "file.openDemoProject" | "file.importDemoFootage")) || crate::hyprcut_site::hidden(id)
}

/// Hyprcut runs as a native Wayland window when there is a Wayland session, so it gets the
/// compositor's own scale. Stock goes through the X11 bridge (for file drops from a file manager),
/// and Omarchy gives bridged apps no scaling at all: on a 4K screen every letter came out tiny.
/// `HYPRCUT_X11=1` goes back to the bridge.
pub fn native_wayland() -> bool {
    enabled() && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) && std::env::var_os("HYPRCUT_X11").is_none()
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The colours of the design system (`design/DESIGN-SYSTEM.md` §2), by their token names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub desk: Color32,
    pub tile: Color32,
    pub well: Color32,
    pub raise: Color32,
    pub sel: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub title: Color32,
    pub voice: Color32,
    pub music: Color32,
    pub fx: Color32,
    pub warn: Color32,
    /// The spare hue: a timeline role colour that sits on the accent swaps with it.
    pub blue: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Palette {
    /// Omarchy's Ristretto theme: what Hyprcut looks like off Omarchy.
    pub const RISTRETTO: Palette = Palette {
        desk: rgb(0x181414),
        tile: rgb(0x2c2525),
        well: rgb(0x211b1b),
        raise: rgb(0x3d2f2a),
        sel: rgb(0x403e41),
        text: rgb(0xe6d9db),
        soft: rgb(0xc3b7b8),
        dim: rgb(0x72696a),
        accent: rgb(0xf38d70),
        title: rgb(0xa8a9eb),
        voice: rgb(0xadda78),
        music: rgb(0x85dacc),
        fx: rgb(0xf9cc6c),
        warn: rgb(0xfd6883),
        blue: rgb(0xf38d70), // Ristretto has no blue: its blue slot is the orange
    };

    /// Tokigami's own look (`design/tokigami-logo/editor.py`, THEMES["granite"]): grey-blue
    /// granite, warm paper text and the seal's vermilion as the one accent. The look a new start
    /// opens in; `hyprcut.look` switches to the Omarchy theme's colours ([`crate::hyprcut_look`]).
    pub const GRANITE: Palette = Palette {
        desk: rgb(0x1d2129),
        tile: rgb(0x242933),
        well: rgb(0x20242d),
        raise: rgb(0x2b313d),
        sel: rgb(0x363d4b),
        text: rgb(0xe4e0d6),
        soft: rgb(0xb7b8bc),
        dim: rgb(0x8a90a0),
        accent: rgb(0xff5a3c),
        title: rgb(0x7aa8ff),
        voice: rgb(0x58a39a),
        music: rgb(0x58a39a),
        fx: rgb(0xe0c46c),
        warn: rgb(0xf07178),
        blue: rgb(0x7aa8ff),
    };

    /// Read `key = "#rrggbb"` lines of an Omarchy `colors.toml`. A missing surface or text key is
    /// worked out from the theme's own `background` and `foreground`, so a light theme stays light;
    /// a missing hue keeps Ristretto's (only a theme with no background at all is Ristretto's).
    pub fn from_toml(text: &str) -> Palette {
        let mut got: [Option<Color32>; 15] = [None; 15];
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
            let Some(hex) = value.strip_prefix('#') else { continue };
            let Ok(v) = u32::from_str_radix(hex.get(..6).unwrap_or(""), 16) else { continue };
            let slot = match key.trim() {
                "darker_background" => 0,
                "background" => 1,
                "dark_background" => 2,
                "lighter_background" => 3,
                "selection" | "selection_background" => 4,
                "foreground" => 5,
                "light_foreground" => 6,
                "dark_foreground" | "muted" => 7,
                "accent" => 8,
                "magenta" => 9,
                "green" => 10,
                "cyan" => 11,
                "yellow" => 12,
                "red" => 13,
                "blue" => 14,
                _ => continue,
            };
            got[slot] = Some(rgb(v));
        }
        let r = Palette::RISTRETTO;
        let bg = got[1].unwrap_or(r.tile);
        let fg = got[5].unwrap_or(r.text);
        // the far side of the background from the text: black under a dark theme, white under a light one
        let away = if light(bg) { Color32::WHITE } else { Color32::BLACK };
        let or = |i: usize, c: Color32| got[i].unwrap_or(c);
        Palette {
            desk: or(0, mix(bg, away, 0.3)),
            tile: bg,
            well: or(2, mix(bg, away, 0.15)),
            raise: or(3, mix(bg, fg, 0.12)),
            sel: or(4, mix(bg, fg, 0.2)),
            text: fg,
            soft: or(6, mix(fg, bg, 0.2)),
            dim: or(7, mix(fg, bg, 0.5)),
            accent: or(8, got[14].unwrap_or(r.accent)),
            title: or(9, r.title),
            voice: or(10, r.voice),
            music: or(11, r.music),
            fx: or(12, r.fx),
            warn: or(13, r.warn),
            blue: or(14, or(8, r.blue)),
        }
    }

    fn theme_text() -> Option<String> {
        let path = std::env::var_os("HYPRCUT_COLORS").map(std::path::PathBuf::from).or_else(|| {
            let home = std::env::var_os("HOME")?;
            Some(std::path::Path::new(&home).join(".local/state/omarchy/current/theme/colors.toml"))
        });
        path.and_then(|p| std::fs::read_to_string(p).ok())
    }

    fn load() -> Palette {
        Palette::theme_text().map_or(Palette::RISTRETTO, |t| Palette::from_toml(&t))
    }
}

/// True once after the Omarchy theme file changed: the palette is already the new one and the
/// caller repaints the theme. A worker looks at the file once a second and wakes the window only
/// when it changed, so an idle window stays asleep (it used to wake itself every second to read
/// the file, which on a laptop is a second of battery each time). A file that is missing for a
/// moment (Omarchy swaps the theme folder) keeps the palette it had.
pub fn theme_changed(ctx: &egui::Context) -> bool {
    if !enabled() {
        return false;
    }
    THEME_WATCH.get_or_init(|| {
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("hyprcut-theme".into()).spawn(move || {
            let mut seen = Palette::theme_text();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let text = Palette::theme_text();
                if text.is_none() || text == seen {
                    continue;
                }
                if let (Some(t), Ok(mut p)) = (text.as_deref(), PALETTE.lock()) {
                    *p = Some(Palette::from_toml(t));
                }
                seen = text;
                THEME_NEW.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        });
    });
    THEME_NEW.swap(false, Ordering::Relaxed)
}

/// The palette in use: Tokigami's granite in the Tokigami look; else the Omarchy theme's, read at
/// start and again when the theme changes.
pub fn palette() -> Palette {
    if crate::hyprcut_look::tokigami() {
        return Palette::GRANITE;
    }
    let Ok(mut p) = PALETTE.lock() else { return Palette::RISTRETTO };
    *p.get_or_insert_with(Palette::load)
}

/// A light colour: relative luminance above the middle grey's.
fn light(c: Color32) -> bool {
    let lum = 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
    lum > 127.5
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Light or dark: from the palette's background (a light Omarchy theme paints light); the app's
/// own Light theme is the suite's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Light,
}

/// The named colours our own panels draw with: the palette's, under the names the old theme gave
/// them (before 16 Dec 2026 upstream had a `Tokens` of its own; craft's theme replaced it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub kind: ThemeKind,
    pub app_bg: Color32,
    pub panel_bg: Color32,
    pub tab_text: Color32,
    pub tab_text_active: Color32,
    pub focus: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub separator: Color32,
    pub hot_text: Color32,
    pub pill_active_bg: Color32,
    pub control_surface: Color32,
    pub control_well: Color32,
    pub danger: Color32,
    pub radius: f32,
}

impl Tokens {
    pub fn ui(size: f32) -> egui::FontId {
        egui::FontId::new(size, egui::FontFamily::Proportional)
    }
    pub fn semibold(size: f32) -> egui::FontId {
        egui::FontId::new(size, egui::FontFamily::Name("semibold".into()))
    }
    pub fn mono(size: f32) -> egui::FontId {
        egui::FontId::new(size, egui::FontFamily::Monospace)
    }
}

/// The colours our panels draw with now.
pub fn tokens() -> Tokens {
    paint(palette())
}

pub fn paint(p: Palette) -> Tokens {
    Tokens {
        kind: if light(p.tile) { ThemeKind::Light } else { ThemeKind::Dark },
        app_bg: p.desk,
        panel_bg: p.tile,
        tab_text: p.dim,
        tab_text_active: p.text,
        focus: p.accent,
        accent: p.accent,
        text: p.text,
        text_dim: p.soft,
        text_faint: p.dim,
        hover: p.raise,
        pressed: p.sel,
        separator: p.raise,
        hot_text: p.accent,
        pill_active_bg: p.raise,
        control_surface: mix(p.tile, p.raise, 0.5),
        control_well: p.well,
        danger: p.warn,
        radius: 0.0,
    }
}

/// With the skin on every interface family draws in JetBrains Mono: each Inter face is handed the
/// mono face's bytes (hooks in `appearance::fonts_with`).
pub fn ui_face(face: &'static [u8]) -> &'static [u8] {
    if enabled() { filmcraft_text::fonts::JETBRAINS_MONO_REGULAR } else { face }
}

// --- Tiles (SPEC 0.1, 0.3) -------------------------------------------------------------------

/// Tile border width (DESIGN-SYSTEM §4).
pub const TILE_BORDER: f32 = 2.0;

fn tile_key(panel: &str) -> egui::Id {
    egui::Id::unique(("hyprcut-tile", panel))
}

/// The dock asks the host for a group view before it draws a group: note the group's whole rect
/// (tab strip and body) for its shown panel, so its body can frame the tile. Leaves the group to
/// the dock (`None`).
pub fn note_group(ui: &egui::Ui, panel: &str, at: craft::ui::docking::GroupAt) -> Option<f32> {
    if let (true, craft::ui::docking::GroupAt::Show(rect)) = (enabled(), at) {
        ui.ctx().data_mut(|d| d.insert_temp(tile_key(panel), rect));
    }
    None
}

/// Frame the tile of `panel` after its body: 2 px `raise`, `accent` when focused. Returns false
/// with the skin off, so the caller draws its stock focus outline.
pub fn paint_tile(ui: &egui::Ui, panel: &str, body: egui::Rect, focused: bool) -> bool {
    if !enabled() {
        return false;
    }
    let rect = ui.ctx().data(|d| d.get_temp::<egui::Rect>(tile_key(panel))).filter(|r| r.contains_rect(body)).unwrap_or(body);
    let p = palette();
    let color = if focused { p.accent } else { p.raise };
    ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(rect).rect_stroke(rect, 0.0, egui::Stroke::new(TILE_BORDER, color), egui::StrokeKind::Inside);
    true
}

/// Panel titles and tab names: lowercase with the skin on (DESIGN-SYSTEM §3). The Audio Meters'
/// group is only as wide as its meters, too narrow for both words in JetBrains Mono (the tab
/// showed "aud"), so there the tab says `meters`; the Hyprcut workspace gives it the room for that.
pub fn title(s: String) -> String {
    if !enabled() {
        return s;
    }
    tab_name(&s)
}

fn tab_name(title: &str) -> String {
    match title {
        "Audio Meters" => "meters".to_string(),
        _ => title.to_lowercase(),
    }
}

// --- craft-ui's own theme (SPEC-v2 A.6) --------------------------------------------------------

/// The dock (group frames, tab strips, dividers, panel menus) is drawn by craft-ui, which has its
/// own theme and never sees our [`Tokens`]: with the stock root it stays the suite's grey whatever
/// the Omarchy theme is. This is the suite's default theme with the dark colours the dock uses
/// pinned to the palette; craft-ui takes it as a library theme. Light mode keeps the suite's own.
fn craft_theme(p: Palette, base: &str) -> Option<craft::theme::ThemeDef> {
    use craft::theme::ColorToken as T;
    let c = |c: Color32| craft::theme::Rgba::rgb(c.r(), c.g(), c.b());
    let builtins = craft::theme::builtins();
    let mut theme = builtins.iter().find(|t| t.id.as_str() == base).or_else(|| builtins.iter().find(|t| t.id.as_str() == craft::theme::SUITE_DEFAULT))?.clone();
    theme.id = craft::theme::ThemeId::parse("hyprcut.tiled").ok()?;
    theme.name = "Tokigami".into();
    theme.seeds.accent = c(p.accent);
    theme.mode_seeds.dark.accent = None;
    theme.pins.dark.colors.extend([
        (T::SurfaceBackground, c(p.desk)),
        (T::SurfaceChrome, c(p.desk)),
        (T::SurfacePanel, c(p.tile)),
        (T::SurfaceRaised, c(p.raise)),
        (T::SurfaceSunken, c(p.well)),
        (T::SurfaceControl, c(p.raise)),
        (T::TextNormal, c(p.text)),
        (T::TextMuted, c(p.dim)),
        (T::TextFaint, c(p.dim)),
        (T::LineDivider, c(p.raise)),
        (T::LineBorder, c(p.raise)),
        (T::LineFrame, c(p.desk)),
        (T::LineGrip, c(p.dim)),
        (T::LineFocus, c(p.accent)),
        (T::StateHover, c(p.raise)),
        (T::StatePressed, c(p.sel)),
        (T::StateSelected, c(p.sel)),
    ]);
    if crate::hyprcut_look::tokigami() {
        // Tokigami's granite all through: the grey family takes the granite's blue tint, and every
        // surface and line the panels draw is pinned to the mock-up's (design/tokigami-logo/editor.py)
        theme.seeds.neutral = c(p.dim);
        theme.pins.dark.colors.extend([
            (T::SurfacePage, c(p.tile)),
            (T::SurfaceCanvas, c(p.well)),
            (T::SurfaceLane, c(p.well)),
            (T::SurfaceTitle, c(p.tile)),
            (T::SurfaceKnob, c(p.text)),
            (T::LineDivider, c(p.sel)),
            (T::LineBorder, c(p.sel)),
            (T::LineControlEdge, c(p.sel)),
            (T::LineOutline, c(p.sel)),
            (T::LineMark, c(p.dim)),
            (T::LineFocusWeak, c(p.sel)),
            (T::TextOnAccent, c(p.desk)),
            (T::TextOnStrong, c(p.desk)),
            (T::AccentText, c(p.accent)),
        ]);
    }
    // an app's own layer (FilmCraft's) sits above the theme's pins: it gets ours too, or the dock
    // keeps the suite's greys (seen in the lab after the upstream merge of 16 Dec 2026)
    let ours = theme.pins.dark.colors.clone();
    for app in theme.apps.values_mut() {
        for (token, color) in &ours {
            app.pins.dark.colors.insert(*token, *color);
            app.pins.dark.refs.remove(token);
        }
    }
    Some(theme)
}

/// The theme craft-ui draws the dock in, rebuilt only when the palette changes (the runtime keys
/// its token cache on the definition).
static CRAFT_THEME: Mutex<Option<(Palette, String, std::sync::Arc<craft::theme::ThemeDef>)>> = Mutex::new(None);

/// The theme craft-ui runs under now (with the skin on, once the first frame set it): the
/// timeline's own theme is built on it (`hyprcut_tl_scheme::scoped`).
pub fn root_theme() -> Option<std::sync::Arc<craft::theme::ThemeDef>> {
    CRAFT_THEME.lock().ok()?.as_ref().map(|(_, _, t)| std::sync::Arc::clone(t))
}

/// The root environment craft-ui runs under: with the skin on, the palette's theme in place of
/// the suite's default. One hook, in `framework::before_input`.
pub fn craft_root(root: craft::ui::runtime::env::RootEnv) -> craft::ui::runtime::env::RootEnv {
    if !enabled() {
        return root;
    }
    let p = palette();
    // the theme the app chose (its sizes and shapes), with our colours; ours again after the first frame
    let base = root.theme_id().as_str().to_string();
    let Ok(mut held) = CRAFT_THEME.lock() else { return root };
    let ours = held.as_ref().is_some_and(|(_, _, t)| t.id.as_str() == base);
    if !ours && held.as_ref().is_none_or(|(of, from, _)| *of != p || *from != base) {
        *held = craft_theme(p, &base).map(|theme| (p, base, std::sync::Arc::new(theme)));
    } else if ours && held.as_ref().is_some_and(|(of, _, _)| *of != p) {
        let from = held.as_ref().map(|(_, f, _)| f.clone()).unwrap_or_default();
        *held = craft_theme(p, &from).map(|theme| (p, from, std::sync::Arc::new(theme)));
    }
    let root = match held.as_ref() {
        Some((_, _, theme)) => root.library_theme(std::sync::Arc::clone(theme)),
        None => root,
    };
    // the Tokigami look's vermilion over any accent the person once chose in Appearance
    if crate::hyprcut_look::tokigami() { root.accent(Some(craft::theme::Rgba::rgb(p.accent.r(), p.accent.g(), p.accent.b()))) } else { root }
}

// --- The marked in and out range (SPEC-v2 A.5) --------------------------------------------------

/// How much of the range colour the zone on the ruler takes (`hyprcut_tl_scheme::range_band`).
#[cfg(test)]
const ZONE: f32 = 0.3;
/// The wash over the tracks inside the range: a hint, not a fill (each scheme's `range_alpha`,
/// 0.06 to 0.08). The ruler band and the two end lines carry the range; at 0.16 a range over the
/// whole film made the tracks run together (Jesper, 16 Dec 2026). No stronger than 0.2: there the
/// end lines drop under 3:1 against a selected clip (the test below).
#[cfg(test)]
const ZONE_OVER_CLIPS: f32 = 0.08;
/// The solid bar along the top of a range band (DESIGN-SYSTEM §6, ruler).
pub const RANGE_BAR: f32 = 6.0;
/// The solid line at each marked end of the range.
pub const RANGE_EDGE: f32 = 2.0;

/// The range band of the Timeline ruler and of a monitor's scrub bar: the zone in the timeline
/// scheme's cool range colour (`hyprcut_tl_scheme.rs`; it was the accent until 17 Dec 2026, and
/// Jesper found it brown), a solid bar on top and a solid line at both ends. False with the skin
/// off: the caller paints its stock grey band.
pub fn range_band(p: &egui::Painter, band: egui::Rect) -> bool {
    if !enabled() {
        return false;
    }
    if band.width() <= 0.0 {
        return true;
    }
    let edge_c = crate::hyprcut_tl_scheme::range_edge();
    p.rect_filled(band, 0.0, crate::hyprcut_tl_scheme::range_band());
    let bar = RANGE_BAR.min(band.height() / 2.0);
    p.rect_filled(egui::Rect::from_min_max(band.min, egui::pos2(band.max.x, band.min.y + bar)), 0.0, edge_c);
    let edge = RANGE_EDGE.min(band.width() / 2.0);
    p.rect_filled(egui::Rect::from_min_max(band.min, egui::pos2(band.min.x + edge, band.max.y)), 0.0, edge_c);
    p.rect_filled(egui::Rect::from_min_max(egui::pos2(band.max.x - edge, band.min.y), band.max), 0.0, edge_c);
    true
}

/// The marked range over the Timeline's tracks, painted after the clips: a faint cool wash from
/// in to out and a solid line at each marked end, so the range reads on top of clips, a
/// selected one included. `mark_in` and `mark_out` are the marks' x (the out mark's after its
/// frame); an unset mark runs to that end of the tracks and gets no line.
pub fn range_over_clips(p: &egui::Painter, tracks: egui::Rect, mark_in: Option<f32>, mark_out: Option<f32>, end: f32) {
    if !enabled() || (mark_in.is_none() && mark_out.is_none()) {
        return;
    }
    let (a, b) = (mark_in.unwrap_or(tracks.min.x), mark_out.unwrap_or(end));
    if b <= a {
        return;
    }
    let p = p.with_clip_rect(tracks.intersect(p.clip_rect()));
    let edge = crate::hyprcut_tl_scheme::range_edge();
    p.rect_filled(egui::Rect::from_min_max(egui::pos2(a, tracks.min.y), egui::pos2(b, tracks.max.y)), 0.0, crate::hyprcut_tl_scheme::range_wash());
    for x in [mark_in.map(|x| x + RANGE_EDGE / 2.0), mark_out.map(|x| x - RANGE_EDGE / 2.0)].into_iter().flatten() {
        p.line_segment([egui::pos2(x, tracks.min.y), egui::pos2(x, tracks.max.y)], egui::Stroke::new(RANGE_EDGE, edge));
    }
}

/// The range behind the Source monitor's waveform view, in the range colour in place of a faint white.
pub fn zone_tint(stock: Color32) -> Color32 {
    if enabled() { crate::hyprcut_tl_scheme::range_band() } else { stock }
}

// --- Timeline clips (SPEC 0.2) ----------------------------------------------------------------

/// Width of the track or label colour edge on a clip (DESIGN-SYSTEM §6).
pub const CLIP_EDGE: f32 = 3.0;

/// The clip body: a quiet `raise` instead of the label colour; a touch lighter when selected,
/// `well` when disabled. Stock fill with the skin off.
pub fn clip_fill(stock: Color32, clip_on: bool, lit: bool) -> Color32 {
    if !enabled() {
        return stock;
    }
    crate::hyprcut_timeline::body(clip_on, lit)
}

pub(crate) fn clip_body(p: Palette, enabled: bool, lit: bool) -> Color32 {
    match (enabled, lit) {
        (false, _) => mix(p.well, p.raise, 0.35), // near the lane, not the lane: it is still a clip
        (true, true) => mix(p.raise, p.text, 0.12),
        (true, false) => p.raise,
    }
}

/// The 3 px left edge in the clip's track or label colour, painted last so thumbnails stay under it.
pub fn clip_edge(p: &egui::Painter, body: egui::Rect, color: Color32, enabled_clip: bool) {
    if !enabled() || body.width() < 1.0 {
        return;
    }
    let _ = (color, enabled_clip); // the colour is the track's role or the clip's own (hyprcut_timeline.rs)
    crate::hyprcut_timeline::edge(p, body);
}

/// Waveform in the track colour at 55 % (DESIGN-SYSTEM §6); stock colour with the skin off.
pub fn waveform_color(stock: Color32, track: Color32) -> Color32 {
    let _ = track;
    crate::hyprcut_timeline::wave(stock)
}

/// Clip label text in the `text` colour.
pub fn clip_label(stock: Color32) -> Color32 {
    crate::hyprcut_timeline::label(stock)
}

/// The theme store's folder: `themes` in Hyprcut's own data folder, not the suite's shared
/// `ArtCraft/themes` in `~/.config`, which other suite apps also read and write. `None` (the
/// suite's folder, as stock has it) with the skin off, for an isolated app (kept in memory), when
/// `CRAFT_SUITE_DIR` names one, or with no data folder. Hook: `appearance.rs` `open_store`.
#[cfg(not(target_arch = "wasm32"))]
pub fn theme_dir(isolated: bool) -> Option<craft::theme_store::SuiteDir> {
    if !enabled() || isolated || std::env::var_os(craft::theme_store::SUITE_DIR_ENV).is_some() {
        return None;
    }
    filmcraft_engine::autosave::default_data_dir().map(|d| craft::theme_store::SuiteDir::at(d.join("themes")))
}

/// Web builds keep the suite's in-memory store.
#[cfg(target_arch = "wasm32")]
pub fn theme_dir(_isolated: bool) -> Option<craft::theme_store::SuiteDir> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_sets_the_keys_it_has() {
        let p = Palette::from_toml("accent = \"#7aa2f7\"\nbackground = '#1a1b26'\nnot a line\nweird = 12\n");
        assert_eq!(p.accent, rgb(0x7aa2f7));
        assert_eq!(p.tile, rgb(0x1a1b26));
        assert_ne!(p.desk, Palette::RISTRETTO.desk, "a missing key comes from the theme's own colours");
    }

    /// A light theme that leaves out the desk, the raised surface and the dim text gets them from
    /// its own background and foreground, not Ristretto's dark brown, and paints as light.
    #[test]
    fn a_light_theme_missing_keys_stays_light() {
        let luma = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        let p = Palette::from_toml("background = \"#f4f1ea\"\nforeground = \"#2a2622\"\naccent = \"#c2552d\"\n");
        for (name, c) in [("desk", p.desk), ("well", p.well), ("raise", p.raise), ("sel", p.sel)] {
            assert!(luma(c) > luma(p.text) + 300, "{name} is a light surface, not another theme's: {c:?}");
        }
        for (name, c) in [("soft", p.soft), ("dim", p.dim)] {
            assert!(luma(c) < luma(p.tile), "{name} text is darker than the light background: {c:?}");
        }
        assert_ne!(p.raise, p.tile, "a raised surface still shows");
        assert_eq!(paint(p).kind, ThemeKind::Light);
        assert_eq!(paint(Palette::RISTRETTO).kind, ThemeKind::Dark);
    }

    /// Under the skin the Settings window hides the rows that do nothing, keeps every wired one and
    /// the few flagged unwired that the app does read; with the skin off it shows them all.
    #[test]
    fn the_skin_hides_the_settings_that_do_nothing() {
        let all: Vec<_> = filmcraft_engine::settings::fields().into_iter().map(|(_, f)| f).collect();
        let hidden: Vec<_> = all.iter().filter(|f| !shows_setting(f, true)).map(|f| f.key).collect();
        assert!(hidden.len() > 50, "most unwired rows go: {}", hidden.len());
        assert!(all.iter().all(|f| shows_setting(f, false)), "stock shows every row");
        for f in &all {
            if f.wired {
                assert!(shows_setting(f, true), "{} is wired and stays", f.key);
            }
        }
        for key in ["audio.editInAuditionLocation", "playback.pauseEncoderQueue", "plugins.developerMode", "playback.enableTransmit"] {
            assert!(hidden.contains(&key), "{key} does nothing and goes");
        }
        for key in WIRED_ANYWAY {
            assert!(all.iter().any(|f| f.key == *key), "{key} is still a settings row");
            assert!(!hidden.contains(key), "{key} is read by the app and stays");
        }
    }

    #[test]
    fn the_panels_draw_on_tiles_over_the_desk() {
        let painted = paint(Palette::RISTRETTO);
        assert_eq!(painted.focus, painted.accent, "one accent for focus and highlight");
        assert_ne!(painted.app_bg, painted.panel_bg, "the gaps show the desk behind the tiles");
    }

    #[test]
    fn the_dock_theme_follows_the_palette_in_dark_and_leaves_light_alone() {
        use craft::theme::{ColorToken as T, Mode};
        let stock = craft::theme::builtins().iter().find(|t| t.id.as_str() == craft::theme::SUITE_DEFAULT).unwrap();
        let tokyo = Palette::from_toml("accent = \"#7aa2f7\"\nbackground = \"#1a1b26\"\n");
        let hex = |c: Color32| craft::theme::Rgba::rgb(c.r(), c.g(), c.b());
        for p in [Palette::RISTRETTO, tokyo] {
            let theme = craft_theme(p, craft::theme::SUITE_DEFAULT).unwrap();
            assert_ne!(theme.id, stock.id, "its own id, so the runtime resolves it from the definition");
            // the strip behind the tabs is the panel surface: it is the palette's tile, not the suite's grey
            assert_eq!(theme.pins.get(Mode::Dark).get(T::SurfacePanel), Some(hex(p.tile)));
            assert_eq!(theme.pins.get(Mode::Light), stock.pins.get(Mode::Light), "Light stays stock");
        }
        assert_ne!(
            craft_theme(Palette::RISTRETTO, craft::theme::SUITE_DEFAULT),
            craft_theme(tokyo, craft::theme::SUITE_DEFAULT),
            "a theme change gives another definition"
        );
    }

    #[test]
    fn a_selected_clip_body_stands_apart_from_a_plain_one() {
        let p = Palette::RISTRETTO;
        let (plain, lit, off) = (clip_body(p, true, false), clip_body(p, true, true), clip_body(p, false, false));
        assert_ne!(plain, lit, "selection shows on the body, not only the outline");
        assert_ne!(plain, off, "a disabled clip looks disabled");
        let luma = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        assert!(luma(lit) > luma(plain), "the selected body is the lighter one");
        assert!(luma(p.text) > luma(lit) + 200, "label text stays readable on a selected body");
    }

    /// WCAG contrast ratio of two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let f = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    /// `over` at `alpha` on top of the opaque `under`.
    fn laid(over: Color32, alpha: f32, under: Color32) -> Color32 {
        mix(under, over, alpha)
    }

    #[test]
    fn the_marked_range_stands_out_on_the_ruler_and_over_a_selected_clip() {
        let tokyo = Palette::from_toml("accent = \"#7aa2f7\"\nbackground = \"#1a1b26\"\nlighter_background = \"#292e42\"\nforeground = \"#c0caf5\"\n");
        for p in [Palette::RISTRETTO, tokyo] {
            let range = crate::hyprcut_tl_scheme::colors_of(crate::hyprcut_tl_scheme::Scheme::Slate, p, false).range_edge;
            // the solid bar and the end lines are controls: 3:1 against what is behind them
            assert!(contrast(range, p.tile) >= 3.0, "range bar on the ruler");
            assert!(contrast(range, Color32::BLACK) >= 3.0, "range bar on a monitor's scrub bar");
            for body in [clip_body(p, true, false), clip_body(p, true, true)] {
                let inside = laid(range, ZONE_OVER_CLIPS, body);
                assert_ne!(inside, body, "a clip inside the range is tinted, selected or not");
                assert!(contrast(range, inside) >= 3.0, "the end lines show against a clip inside the range");
                assert!(contrast(p.text, inside) >= 4.5, "the clip's name stays readable inside the range");
            }
            // selection still tells inside the range: the selected body stays the lighter one
            let (plain, lit) = (laid(range, ZONE_OVER_CLIPS, clip_body(p, true, false)), laid(range, ZONE_OVER_CLIPS, clip_body(p, true, true)));
            assert_ne!(plain, lit);
            // and the zone on the ruler is not the ruler
            assert_ne!(laid(range, ZONE, p.tile), p.tile);
        }
    }
}
