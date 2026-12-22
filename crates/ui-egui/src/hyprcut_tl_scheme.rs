//! Tokigami: the timeline's colour schemes and audio colours (Jesper Makes fork, 17 Dec 2026).
//!
//! Jesper found the timeline flat ("a little bit meh"): lanes, headers and ruler in one grey, the
//! two sound tracks in two near-equal greens, and the marked range a muddy brown (the seal's
//! vermilion washed over grey-blue). Here every part of the timeline gets a grey of its own and the
//! range a cool tint, with the red playhead kept. Write-up: our design notes on timeline colours, 17 Dec 2026.
//!
//! - **Schemes** ([`Scheme`]): four, picked in View ▸ Timeline Colours (`hyprcut.timelineScheme`),
//!   kept in `hyprcut-timeline` in the data folder. In the Tokigami look each is a fixed table; in
//!   the Omarchy look the greys and the audio colours come from the theme, and the scheme only
//!   decides how hard the separations are.
//! - **Greys**: the timeline is drawn under a theme of its own ([`scoped`]): craft's timeline widget
//!   reads its lanes, headers, ruler, track lines and the gap between video and audio from theme
//!   tokens, and only inside the timeline do those tokens take the scheme's greys.
//! - **Audio colours** ([`Swatch`], eight): per kind of sound (camera, voice, music, effects) with
//!   the scheme's default, changed per kind in the data folder (the way he likes voice-over to look
//!   holds for every film), and per track in the film (`hyprcut.audioColor`, on the track's label).
//!   Both from a sound track header's right-click.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use egui::Color32;
use filmcraft_engine::hyprcut_tl_colours as reg;
pub use filmcraft_engine::hyprcut_tl_colours::Swatch;
use filmcraft_project::Label;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::{Palette, enabled, mix, palette};
use crate::hyprcut_timeline::Role;

/// The file in the data folder that keeps the scheme and the kinds' colours.
const FILE: &str = filmcraft_engine::hyprcut_settings::TIMELINE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Cool slate greys, steel-blue camera sound.
    Slate,
    /// Neutral graphite, teal and cyan sound.
    Graphite,
    /// Ink-blue lanes, a pastel per kind.
    Ink,
    /// Near-black lanes, bright lines and full colours.
    Contrast,
}

impl Scheme {
    pub const ALL: [Scheme; 4] = [Scheme::Slate, Scheme::Graphite, Scheme::Ink, Scheme::Contrast];

    pub fn key(self) -> &'static str {
        match self {
            Scheme::Slate => "slate",
            Scheme::Graphite => "graphite",
            Scheme::Ink => "ink",
            Scheme::Contrast => "contrast",
        }
    }

    pub fn parse(s: &str) -> Option<Scheme> {
        let s = s.trim().to_lowercase();
        Scheme::ALL.into_iter().find(|w| w.key() == s || (s == "high contrast" && *w == Scheme::Contrast))
    }

    fn index(self) -> u8 {
        Scheme::ALL.iter().position(|s| *s == self).unwrap_or(0) as u8
    }
}

/// A sound track's kind, for its default colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Camera,
    Voice,
    Music,
    Effects,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Camera, Kind::Voice, Kind::Music, Kind::Effects];

    pub fn key(self) -> &'static str {
        reg::KINDS[self as usize]
    }

    pub fn parse(s: &str) -> Option<Kind> {
        let s = s.trim().to_lowercase();
        let s = match s.as_str() {
            "voice-over" | "vo" => "voice",
            "camera sound" | "clip" | "clipsound" => "camera",
            "sfx" | "sound effects" | "fx" => "effects",
            other => other,
        };
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }

    pub fn of(role: Role) -> Option<Kind> {
        match role {
            Role::Picture => None,
            Role::ClipSound => Some(Kind::Camera),
            Role::Voice => Some(Kind::Voice),
            Role::Music => Some(Kind::Music),
            Role::Effects => Some(Kind::Effects),
        }
    }
}

/// What the timeline is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// The header column (track headers, the head block, the Mix row).
    pub header: Color32,
    /// A track's lane where it has no clip.
    pub lane: Color32,
    /// The time area where there is no track (above the top video track, below the last audio one).
    pub void: Color32,
    /// The line between two tracks.
    pub line: Color32,
    /// The ruler.
    pub ruler: Color32,
    /// The gap between the video and the audio tracks, and its rule.
    pub gap: Color32,
    pub gap_line: Color32,
    pub hover: Color32,
    /// Picture clips: body and edge.
    pub picture: (Color32, Color32),
    /// The marked range: its tint over the tracks (with its strength) and its ends.
    pub range: Color32,
    pub range_alpha: f32,
    pub range_edge: Color32,
}

/// A scheme's fixed table (the Tokigami look).
struct Table {
    header: u32,
    lane: u32,
    void: u32,
    line: u32,
    ruler: u32,
    gap: u32,
    gap_line: u32,
    hover: u32,
    picture: (u32, u32),
    /// Each swatch's edge colour, in [`Swatch::ALL`] order; a body is the edge sunk toward the lane.
    swatches: [u32; 8],
    body_sink: f32,
    /// Camera, voice, music, effects.
    kinds: [Swatch; 4],
    range: u32,
    range_alpha: f32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const SLATE: Table = Table {
    header: 0x2a313e,
    lane: 0x1b2029,
    void: 0x111419,
    line: 0x0d1014,
    ruler: 0x2e3645,
    gap: 0x0b0d11,
    gap_line: 0x46505f,
    hover: 0x323b4a,
    picture: (0x34425c, 0x7f9fd6),
    swatches: [0x5fb3ad, 0x6f9ed6, 0x8fbf8a, 0xd6bf7f, 0xd68a9a, 0xa996dc, 0x8fd0e6, 0x9aa5b8],
    body_sink: 0.6,
    kinds: [Swatch::Steel, Swatch::Teal, Swatch::Lavender, Swatch::Sand],
    range: 0x9fc7ff,
    range_alpha: 0.07,
};

const GRAPHITE: Table = Table {
    header: 0x2c2d32,
    lane: 0x1b1c1f,
    void: 0x111213,
    line: 0x0c0c0d,
    ruler: 0x303237,
    gap: 0x0a0a0b,
    gap_line: 0x4a4c52,
    hover: 0x35373c,
    picture: (0x3a3e46, 0xa3abb8),
    swatches: [0x3fbfb4, 0x5a9fd4, 0x6cc28a, 0xd9c36a, 0xe0829a, 0x9f8fe0, 0x5fd4ec, 0x9aa1ab],
    body_sink: 0.6,
    kinds: [Swatch::Teal, Swatch::Ice, Swatch::Steel, Swatch::Sand],
    range: 0x7fe6e0,
    range_alpha: 0.07,
};

const INK: Table = Table {
    header: 0x252e4e,
    lane: 0x161c38,
    void: 0x0d1126,
    line: 0x090c1c,
    ruler: 0x29335a,
    gap: 0x080a16,
    gap_line: 0x3d4a75,
    hover: 0x2d3860,
    picture: (0x2e3a63, 0x9cb2f0),
    swatches: [0x8fd8cc, 0x9cc0f0, 0xb3dba0, 0xf0d9a0, 0xf0aabb, 0xc8b4f2, 0xa8e4f2, 0xb0b8cc],
    body_sink: 0.68,
    kinds: [Swatch::Sage, Swatch::Lavender, Swatch::Ice, Swatch::Sand],
    range: 0xb4c0ff,
    range_alpha: 0.08,
};

const CONTRAST: Table = Table {
    header: 0x2e3440,
    lane: 0x101216,
    void: 0x050607,
    line: 0x3e4552,
    ruler: 0x353c48,
    gap: 0x000000,
    gap_line: 0x737c8f,
    hover: 0x3d4554,
    picture: (0x3f4d68, 0xa9c2f5),
    swatches: [0x22c7b8, 0x4aa3ff, 0x4fd67a, 0xffc935, 0xff6f91, 0xa98bff, 0x3fe0ff, 0xb4bfd0],
    body_sink: 0.6,
    kinds: [Swatch::Steel, Swatch::Sage, Swatch::Lavender, Swatch::Sand],
    range: 0xffffff,
    range_alpha: 0.06,
};

fn table(s: Scheme) -> &'static Table {
    match s {
        Scheme::Slate => &SLATE,
        Scheme::Graphite => &GRAPHITE,
        Scheme::Ink => &INK,
        Scheme::Contrast => &CONTRAST,
    }
}

// ------------------------------------------------------------------ state

/// The scheme in use (index into [`Scheme::ALL`]); Slate on a new data folder.
static SCHEME: AtomicU8 = AtomicU8::new(0);
/// The kinds' colours the person chose, over the scheme's.
static KINDS: Mutex<[Option<Swatch>; 4]> = Mutex::new([None; 4]);
static DIR: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

pub fn scheme() -> Scheme {
    Scheme::ALL.get(usize::from(SCHEME.load(Ordering::Relaxed))).copied().unwrap_or(Scheme::Slate)
}

fn kind_choice(k: Kind) -> Option<Swatch> {
    KINDS.lock().ok().and_then(|g| g[k as usize])
}

/// Read what the data folder `dir` keeps (once, at start, with the look).
pub fn load_from(dir: &std::path::Path) {
    let (s, kinds) = read(&filmcraft_engine::hyprcut_settings::read_text(dir, FILE));
    SCHEME.store(s.index(), Ordering::Relaxed);
    if let Ok(mut g) = KINDS.lock() {
        *g = kinds;
    }
    if let Ok(mut d) = DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
}

/// The file's `scheme=` and `<kind>=` lines; what is missing or unknown keeps the default.
fn read(text: &str) -> (Scheme, [Option<Swatch>; 4]) {
    let mut kinds = [None; 4];
    let mut s = Scheme::Slate;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match (k.trim(), Kind::parse(k)) {
            ("scheme", _) => s = Scheme::parse(v).unwrap_or(s),
            (_, Some(kind)) => kinds[kind as usize] = Swatch::parse(v),
            _ => {}
        }
    }
    (s, kinds)
}

fn write(s: Scheme, kinds: [Option<Swatch>; 4]) -> String {
    let mut text = format!("scheme={}\n", s.key());
    for k in Kind::ALL {
        if let Some(w) = kinds[k as usize] {
            text.push_str(&format!("{}={}\n", k.key(), w.key()));
        }
    }
    text
}

fn keep() {
    let Some(dir) = DIR.lock().ok().and_then(|d| d.clone()) else { return };
    let kinds = KINDS.lock().map(|g| *g).unwrap_or([None; 4]);
    filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), write(scheme(), kinds).into_bytes());
}

pub fn set_scheme(s: Scheme) {
    SCHEME.store(s.index(), Ordering::Relaxed);
    keep();
}

pub fn set_kind(k: Kind, w: Option<Swatch>) {
    if let Ok(mut g) = KINDS.lock() {
        g[k as usize] = w;
    }
    keep();
}

// ------------------------------------------------------------------ colours

fn dark(p: Palette) -> bool {
    let lum = |c: Color32| 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    lum(p.text) > lum(p.tile)
}

/// The scheme's colours for `s` over the palette `p`: the table in the Tokigami look, the theme's
/// own colours in the Omarchy look.
pub fn colors_of(s: Scheme, p: Palette, tokigami: bool) -> Colors {
    if tokigami {
        let t = table(s);
        return Colors {
            header: rgb(t.header),
            lane: rgb(t.lane),
            void: rgb(t.void),
            line: rgb(t.line),
            ruler: rgb(t.ruler),
            gap: rgb(t.gap),
            gap_line: rgb(t.gap_line),
            hover: rgb(t.hover),
            picture: (rgb(t.picture.0), rgb(t.picture.1)),
            range: rgb(t.range),
            range_alpha: t.range_alpha,
            range_edge: rgb(t.range),
        };
    }
    // The Omarchy theme: its greys pulled apart, its blue for the range (cyan when blue is the accent).
    let strong = s == Scheme::Contrast;
    let low = if dark(p) { p.desk } else { p.text };
    let range = if dist(p.blue, p.accent) < 70.0 { p.music } else { p.blue };
    Colors {
        header: mix(p.tile, p.raise, 0.5),
        lane: if strong { mix(p.desk, low, 0.35) } else { mix(p.well, p.desk, 0.5) },
        void: mix(p.desk, low, if strong { 0.7 } else { 0.45 }),
        line: if strong { p.sel } else { mix(p.desk, low, 0.4) },
        ruler: p.raise,
        gap: mix(p.desk, low, 0.6),
        gap_line: if strong { p.dim } else { p.sel },
        hover: p.sel,
        picture: (p.raise, p.soft),
        range,
        range_alpha: 0.08,
        range_edge: range,
    }
}

fn dist(a: Color32, b: Color32) -> f32 {
    let d = |x: u8, y: u8| (f32::from(x) - f32::from(y)).powi(2);
    (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
}

/// The colours in use now.
pub fn colors() -> Colors {
    colors_of(scheme(), palette(), crate::hyprcut_look::tokigami())
}

/// A swatch's edge colour (the bright one: edge, waveform) under `s` and `p`.
pub fn swatch_of(s: Scheme, p: Palette, tokigami: bool, w: Swatch) -> Color32 {
    let i = Swatch::ALL.iter().position(|x| *x == w).unwrap_or(0);
    if tokigami {
        return rgb(table(s).swatches[i]);
    }
    let hues = [p.music, p.blue, p.voice, p.fx, p.warn, p.title, mix(p.music, p.text, 0.4), p.dim];
    hues[i]
}

/// A swatch's edge colour in use now.
pub fn swatch(w: Swatch) -> Color32 {
    swatch_of(scheme(), palette(), crate::hyprcut_look::tokigami(), w)
}

/// The body under a swatch's edge: the edge sunk toward the lane.
pub fn body_of(s: Scheme, p: Palette, tokigami: bool, w: Swatch) -> Color32 {
    let sink = if tokigami { table(s).body_sink } else { 0.62 };
    mix(swatch_of(s, p, tokigami, w), colors_of(s, p, tokigami).lane, sink)
}

/// The colour a kind of sound has by default: the person's choice, else the scheme's. In the
/// Omarchy look with no choice, `None`: the timeline keeps the theme's role colours.
pub fn kind_swatch(k: Kind) -> Option<Swatch> {
    kind_choice(k).or_else(|| crate::hyprcut_look::tokigami().then(|| table(scheme()).kinds[k as usize]))
}

/// A sound clip's (body, edge) on a track of `role` with the track's own colour `track`, or `None`
/// for picture and for the Omarchy look's role colours.
pub fn sound(role: Role, track: Option<Swatch>) -> Option<(Color32, Color32)> {
    if !enabled() {
        return None;
    }
    let w = track.or_else(|| Kind::of(role).and_then(kind_swatch))?;
    let (s, p, t) = (scheme(), palette(), crate::hyprcut_look::tokigami());
    Some((body_of(s, p, t, w), swatch_of(s, p, t, w)))
}

/// A picture clip's (body, edge) in the Tokigami look.
pub fn picture() -> Option<(Color32, Color32)> {
    crate::hyprcut_look::tokigami().then(|| colors().picture)
}

/// The track's own colour, from its label.
pub fn of_label(l: Option<Label>) -> Option<Swatch> {
    l.map(Swatch::of_label)
}

/// Hook, `panels/timeline/model.rs`: craft tints a labelled track's header and lane in the label
/// preset's colour. Ours carry the colour on the clips (the label is where the film keeps it), so
/// with the skin on there is no tint.
pub fn lane_tint<T>(stock: Option<T>) -> Option<T> {
    if enabled() { None } else { stock }
}

// ------------------------------------------------------------------ the timeline's own theme

/// The theme the timeline is drawn under, built when the scheme or the palette changes.
static THEME: Mutex<Option<(Colors, String, Arc<craft::theme::ThemeDef>)>> = Mutex::new(None);

fn theme_for(c: Colors, base: &Arc<craft::theme::ThemeDef>) -> Arc<craft::theme::ThemeDef> {
    use craft::theme::ColorToken as T;
    let rgba = |c: Color32| craft::theme::Rgba::rgb(c.r(), c.g(), c.b());
    let mut theme = (**base).clone();
    if let Ok(id) = craft::theme::ThemeId::parse("hyprcut.timeline") {
        theme.id = id;
    }
    // craft paints a track's header and lane as one row in `surface.panel`: it takes the lane's
    // grey, and `header_column` lifts the header column to its own afterwards
    let pins = [
        (T::SurfacePanel, rgba(c.lane)),
        (T::SurfaceLane, rgba(c.void)),
        (T::SurfaceCanvas, rgba(c.line)),
        (T::SurfaceChrome, rgba(c.ruler)),
        (T::DataPaneGap, rgba(c.gap)),
        (T::LineDivider, rgba(c.gap_line)),
        (T::StateHover, rgba(c.hover)),
    ];
    theme.pins.dark.colors.extend(pins);
    for app in theme.apps.values_mut() {
        for (token, color) in pins {
            app.pins.dark.colors.insert(token, color);
            app.pins.dark.refs.remove(&token);
        }
    }
    Arc::new(theme)
}

/// Hook, `panels.rs`: shows the Timeline panel (`body`, over `rect`) under its own theme, so its lanes,
/// headers, ruler and lines take the scheme's greys and no other panel does. With the skin off, or
/// before the app's theme is known, `body` as it is. `body` runs once a pass: a container's measuring
/// run is skipped, and should the container not run it for real, it runs plainly after.
pub fn scoped<R>(ui: &mut egui::Ui, rect: egui::Rect, mut body: impl FnMut(&mut egui::Ui) -> R) -> R {
    use craft::ui::contract::ShowContainer as _;
    let Some(base) = enabled().then(crate::hyprcut::root_theme).flatten() else {
        return body(ui);
    };
    let c = colors();
    let def = THEME.lock().ok().map(|mut held| {
        let fresh = held.as_ref().is_some_and(|(of, from, _)| *of == c && from.as_str() == base.id.as_str());
        if !fresh {
            *held = Some((c, base.id.as_str().to_string(), theme_for(c, &base)));
        }
        held.as_ref().map(|(_, _, t)| Arc::clone(t))
    });
    let Some(def) = def.flatten() else { return body(ui) };
    let mut out = None;
    let _ = craft::ui::layout_components::Stack::new().fill().theme(craft::ui::runtime::env::ThemeScope::new().theme(def)).show_at(ui, rect, |ui, cx| {
        if out.is_none() && !cx.memory.is_peek() {
            out = Some(body(ui));
        }
    });
    match out {
        Some(r) => r,
        None => body(ui),
    }
}

/// How much white lifts the lane's grey to the header's: craft draws a track's header and lane as
/// one row in one colour, so the header column is that colour with a light wash over it.
fn header_lift(c: &Colors) -> f32 {
    let lum = |c: Color32| 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    ((lum(c.header) - lum(c.lane)) / (255.0 - lum(c.lane)).max(1.0)).clamp(0.0, 0.3)
}

/// The header column as the eye gets it: the lane lifted toward white.
pub fn header_seen(c: &Colors) -> Color32 {
    mix(c.lane, Color32::WHITE, header_lift(c))
}

/// Hook, `hyprcut_timeline::over`: the header column (the panel's left edge to the lanes) lifted to
/// the header's grey, over the whole height of the panel: one rectangle.
pub fn header_column(p: &egui::Painter, panel: egui::Rect, lanes_left: f32) {
    if !enabled() || lanes_left <= panel.min.x {
        return;
    }
    let c = colors();
    let col = egui::Rect::from_min_max(panel.min, egui::pos2(lanes_left, panel.max.y));
    p.rect_filled(col, 0.0, crate::hyprcut_timeline::wash(Color32::WHITE, header_lift(&c)));
}

// ------------------------------------------------------------------ the marked range

/// The marked range's tint over the tracks: the scheme's cool colour, faint.
pub fn range_wash() -> Color32 {
    let c = colors();
    crate::hyprcut_timeline::wash(c.range, c.range_alpha)
}

/// The marked range's end lines, its band's bar on the ruler, and its length tag.
pub fn range_edge() -> Color32 {
    colors().range_edge
}

/// The range band on the ruler and a monitor's scrub bar.
pub fn range_band() -> Color32 {
    crate::hyprcut_timeline::wash(colors().range, 0.3)
}

// ------------------------------------------------------------------ commands and menus

/// Hook, `menus::invoke_command`: the scheme, and a kind's colour. A track's colour is the
/// engine's (`hyprcut.audioColor` with `track`), so it falls through.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !enabled() {
        return None;
    }
    if let Some((_, _)) = reg::SCHEME_ITEMS.iter().find(|(i, _)| *i == id) {
        let key = id.rsplit('.').next().unwrap_or("");
        return Some(pick(app, key));
    }
    if id == reg::SCHEME {
        return Some(match params.get("scheme").and_then(Value::as_str) {
            Some(s) => pick(app, s),
            None => Ok(json!({"scheme": scheme().key(), "schemes": Scheme::ALL.map(Scheme::key)})),
        });
    }
    if id == reg::AUDIO_COLOR
        && let Some(k) = params.get("kind")
    {
        let Some(kind) = k.as_str().and_then(Kind::parse) else {
            return Some(Err(tlf!("No kind called {name}: camera, voice, music or effects.", name = k.to_string())));
        };
        let w = match params.get("color") {
            Some(Value::Null) | None => None,
            Some(v) => match v.as_str().and_then(Swatch::parse) {
                Some(w) => Some(w),
                None => return Some(Err(tlf!("No colour called {name}.", name = v.to_string()))),
            },
        };
        set_kind(kind, w);
        app.ui.status = tl!("Audio colour changed").to_string();
        return Some(Ok(json!({"kind": kind.key(), "color": kind_swatch(kind).map(Swatch::key)})));
    }
    None
}

fn pick(app: &mut FilmcraftApp, key: &str) -> Result<Value, String> {
    let Some(s) = Scheme::parse(key) else {
        return Err(tlf!("No timeline scheme called {name}: slate, graphite, ink or contrast.", name = key));
    };
    set_scheme(s);
    app.ui.status = if crate::hyprcut_look::tokigami() {
        tlf!("Timeline colours: {name}", name = scheme_name(s))
    } else {
        tlf!("Timeline colours: {name} (in the Omarchy look the colours come from the theme)", name = scheme_name(s))
    };
    Ok(json!({"scheme": s.key(), "fromTheme": !crate::hyprcut_look::tokigami()}))
}

pub fn scheme_name(s: Scheme) -> String {
    match s {
        Scheme::Slate => tl!("Slate"),
        Scheme::Graphite => tl!("Graphite"),
        Scheme::Ink => tl!("Ink"),
        Scheme::Contrast => tl!("High Contrast"),
    }
    .to_string()
}

fn swatch_name(w: Swatch) -> String {
    match w {
        Swatch::Teal => tl!("Teal"),
        Swatch::Steel => tl!("Steel Blue"),
        Swatch::Sage => tl!("Sage"),
        Swatch::Sand => tl!("Sand"),
        Swatch::Rose => tl!("Rose"),
        Swatch::Lavender => tl!("Lavender"),
        Swatch::Ice => tl!("Ice"),
        Swatch::Slate => tl!("Slate Grey"),
    }
    .to_string()
}

fn kind_name(k: Kind) -> String {
    match k {
        Kind::Camera => tl!("Camera Sound"),
        Kind::Voice => tl!("Voice-over"),
        Kind::Music => tl!("Music"),
        Kind::Effects => tl!("Sound Effects"),
    }
    .to_string()
}

/// Hook, `menus::state_of`: the tick on the scheme in use.
pub fn checked(id: &str) -> Option<bool> {
    reg::SCHEME_ITEMS.iter().find(|(i, _)| *i == id).map(|(i, _)| i.rsplit('.').next() == Some(scheme().key()))
}

/// Hook, the sound track header's menu: its colour, and its kind's colour for every such track.
/// Automation ids `timeline.track.<A1…>.menu.audioColor.<colour>` and `.kindColor.<colour>`.
pub fn track_menu(app: &FilmcraftApp, track: filmcraft_project::TrackId, label: &str) -> Vec<craft::menu::Node> {
    use craft::keymap::CommandRef;
    use craft::menu::{Item, Node};
    let Some(tr) = (enabled()).then(|| app.session.active_sequence()).flatten().and_then(|s| s.audio_tracks.iter().find(|t| t.id == track)) else {
        return Vec::new();
    };
    let kind = Kind::of(crate::hyprcut_timeline::role_of(tr.kind, &tr.name)).unwrap_or(Kind::Camera);
    let own = of_label(tr.label);
    let key = |part: &str| format!("timeline.track.{label}.menu.{part}");
    let mut mine = vec![Node::from(
        Item::new(CommandRef::with_params(reg::AUDIO_COLOR, json!({"track": track.0, "color": null})), tlf!("Like Every {kind} Track", kind = kind_name(kind)))
            .radio(own.is_none())
            .key(key("audioColor.kind")),
    )];
    let mut every = Vec::new();
    let now = kind_swatch(kind);
    for w in Swatch::ALL {
        mine.push(Node::from(
            Item::new(CommandRef::with_params(reg::AUDIO_COLOR, json!({"track": track.0, "color": w.key()})), swatch_name(w))
                .swatch(swatch(w))
                .radio(own == Some(w))
                .key(key(&format!("audioColor.{}", w.key()))),
        ));
        every.push(Node::from(
            Item::new(CommandRef::with_params(reg::AUDIO_COLOR, json!({"kind": kind.key(), "color": w.key()})), swatch_name(w))
                .swatch(swatch(w))
                .radio(now == Some(w))
                .key(key(&format!("kindColor.{}", w.key()))),
        ));
    }
    every.push(Node::from(
        Item::new(CommandRef::with_params(reg::AUDIO_COLOR, json!({"kind": kind.key(), "color": null})), tl!("The Scheme's Colour").to_string())
            .radio(kind_choice(kind).is_none())
            .key(key("kindColor.scheme")),
    ));
    vec![
        Node::submenu(tl!("Track Colour").to_string(), mine).keyed(key("audioColor")),
        Node::submenu(tlf!("Colour for Every {kind} Track", kind = kind_name(kind)), every).keyed(key("kindColor")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast of two colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let l = |c: Color32| {
            let ch = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (l(a), l(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// In every scheme a clip stands off its lane (3:1, AGENTS rule 21: its edge and its waveform
    /// are what show it is there), names read on the header and on a clip (4.5:1), the range's ends
    /// stand off a lane, and the playhead's red is no audio colour.
    #[test]
    fn every_scheme_reads() {
        let p = Palette::GRANITE;
        for s in Scheme::ALL {
            let c = colors_of(s, p, true);
            assert!(contrast(p.text, header_seen(&c)) >= 4.5, "{s:?}: names on the header");
            assert!(contrast(header_seen(&c), c.header) < 1.1, "{s:?}: the lifted lane is the header's grey");
            assert!(contrast(c.range_edge, c.lane) >= 3.0, "{s:?}: the range's ends");
            assert!(contrast(c.picture.1, c.lane) >= 3.0, "{s:?}: a picture clip's edge");
            for w in Swatch::ALL {
                let (body, edge) = (body_of(s, p, true, w), swatch_of(s, p, true, w));
                assert!(contrast(edge, c.lane) >= 3.0, "{s:?} {w:?}: a sound clip's edge on its lane");
                assert!(contrast(p.text, body) >= 4.5, "{s:?} {w:?}: a name on a sound clip");
                assert!(dist(edge, p.accent) >= 70.0, "{s:?} {w:?}: sits on the playhead's red");
            }
        }
    }

    /// The parts of the timeline are told apart by their greys: header, lane, ruler and gap all
    /// differ, and the four kinds of sound have four colours in every scheme.
    #[test]
    fn every_part_has_its_own_grey_and_every_kind_its_colour() {
        for s in Scheme::ALL {
            let c = colors_of(s, Palette::GRANITE, true);
            let parts = [c.header, c.lane, c.void, c.ruler, c.gap, c.line];
            for (i, a) in parts.iter().enumerate() {
                for b in &parts[i + 1..] {
                    assert_ne!(a, b, "{s:?}");
                }
            }
            let kinds: std::collections::HashSet<_> = table(s).kinds.into_iter().collect();
            assert_eq!(kinds.len(), 4, "{s:?}");
        }
    }

    /// The range is cool, never the accent's warm wash it was: more blue than red in every scheme
    /// and in the Omarchy look of the default theme.
    #[test]
    fn the_range_is_cool() {
        for s in Scheme::ALL {
            for (p, t) in [(Palette::GRANITE, true), (Palette::RISTRETTO, false)] {
                let r = colors_of(s, p, t).range;
                assert!(r.b() >= r.r(), "{s:?}: {r:?}");
                assert_ne!(r, p.accent);
            }
        }
    }

    /// What the data folder keeps reads back as it was written, and a file with nothing we know
    /// gives the defaults.
    #[test]
    fn the_choice_is_kept() {
        let kinds = [None, Some(Swatch::Rose), None, Some(Swatch::Ice)];
        assert_eq!(read(&write(Scheme::Ink, kinds)), (Scheme::Ink, kinds));
        assert_eq!(read("scheme=brown\nvoice=mud\n"), (Scheme::Slate, [None; 4]));
        assert_eq!(read("scheme = High Contrast\n"), (Scheme::Contrast, [None; 4]));
    }
}
