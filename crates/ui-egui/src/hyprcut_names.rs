//! Hyprcut names (Jesper Makes fork): no FilmCraft or ArtCraft name, link or logo reaches the
//! person using Hyprcut, except the one credit on the start screen and in About.
//!
//! How: the interface's strings stay FilmCraft's own English keys (so every upstream merge stays
//! clean) and are renamed where they are looked up. [`shown`] is hooked into the translation layer
//! (`i18n::Language::tr`, `i18n::tr_ctx`), which every `tl!`, `tlf!` and menu label goes through,
//! in every language. Texts that bypass it (window titles, start-up error boxes, the status line)
//! call [`shown`] or [`shown_owned`] themselves. Links to FilmCraft's own services are taken out
//! of the menus ([`hidden_command`]) and About is our own ([`about`]).
//!
//! Everything here only acts when the skin is on; with `HYPRCUT_SKIN=off` the app is stock.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

/// The Wayland app id and X11 class of every Hyprcut window. It matches the launcher's desktop
/// entry (`tools/falcon/hyprcut.desktop.in`), so the compositor shows our name and icon.
pub const APP_ID: &str = "com.jespermakes.tokigami";

/// The credit as the start screen shows it, in two lines that fit the side column. No person is
/// named there: the licence line is followed by the "tokigami.org" and "people" links
/// (`hyprcut_people::credit_links`), and About lists the people (Jesper, 19 Dec 2026).
pub const CREDIT_LINES: [&str; 2] = ["a fork of FilmCraft (storytold/filmcraft)", "MIT OR Apache-2.0"];

/// The one credit, as About shows it. The licence wants it findable.
pub const CREDIT: &str = "Tokigami is a fork of FilmCraft (storytold/filmcraft), MIT OR Apache-2.0";

/// The window icon: the red seal (`design/tokigami-logo/icons/`), in place of FilmCraft's.
pub const ICON_PNG: &[u8] = include_bytes!("../../../design/tokigami-logo/icons/png/256-apps-tokigami.png");

/// The red seal as a vector, for About and the stock Import screen in place of the ArtCraft wordmark.
pub const SEAL_SVG: &[u8] = include_bytes!("../../../design/tokigami-logo/icons/tokigami-app.svg");

const THEIRS: &str = filmcraft_time::hyprcut_app::UPSTREAM;
const OURS: &str = filmcraft_time::hyprcut_app::HYPRCUT;

/// Phrases that name FilmCraft's people, or the fork's credit to it, not this app: they keep their
/// name (it is their credit). The credit's line also reaches the access tree through [`shown`],
/// so a screen reader would otherwise read "a fork of Tokigami".
const KEPT: [&str; 4] = filmcraft_time::hyprcut_app::KEPT;

/// `text` with FilmCraft's name replaced by ours. Pure: it does not look at the skin switch.
/// Borrowed when there is nothing to change.
pub fn rename(text: &str) -> Cow<'_, str> {
    if !text.contains(THEIRS) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(THEIRS) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match KEPT.iter().find(|k| tail.starts_with(**k)) {
            Some(kept) => {
                out.push_str(kept);
                rest = &tail[kept.len()..];
            }
            None => {
                out.push_str(OURS);
                rest = &tail[THEIRS.len()..];
            }
        }
    }
    out.push_str(rest);
    if out == text { Cow::Borrowed(text) } else { Cow::Owned(out) }
}

/// Words of FilmCraft's we say differently (Jesper, 15 Dec 2026). "Program" is TV control-room
/// language for the feed on air; the panel plays the film being cut, so it is the Preview. Longest
/// first, so "Program Monitor" goes whole. Every English text with "Program" names that monitor.
/// Our About has no community links (FilmCraft's Discord and website), so its tooltip does not offer them.
const WORDS: [(&str, &str); 5] = [
    ("version, community links and credits", "version and credits"),
    ("Program Monitors", "Preview"),
    ("Program Monitor", "Preview"),
    ("Program monitor", "Preview"),
    ("Program", "Preview"),
];

/// FilmCraft's music retiming carries Adobe's feature name; ours says what it does: it fits the
/// music to a length (Jesper, 16 Dec 2026, AGENTS rule 22). The command ids stay `clip.remix*`.
/// Whole phrases first, so each menu item gets its own words; then the word itself.
const FIT_WORDS: [(&str, &str); 12] = [
    (
        "Drag the edge of a music clip to remix it to the new duration at musically matching beats.",
        "Drag the end of a music clip to fit the music to the new length. It is cut at beats that match.",
    ),
    ("Remix Properties…", "Fit Music to Length…"),
    ("Remix Properties", "Fit Music to Length"),
    ("Enable Remix", "Fit Music"),
    ("Revert Remix", "Undo Fit"),
    ("Remix Tool", "Fit Music Tool"),
    ("Remixed", "Fitted"),
    ("remixed", "fitted"),
    ("Remixing", "Fitting"),
    ("remixing", "fitting"),
    ("Remix", "Fit Music"),
    ("remix", "fit"),
];

/// Three features FilmCraft names after another company's product features (AGENTS rule 22). Ours
/// say what the feature does (our design notes on feature names, 18 Dec 2026). One table, so Jesper swaps a
/// name in one edit. Shown text only: command ids (`essentialSound.set`), automation keys and saved
/// layouts keep the old words. Each row also covers its plural and its lowercase form.
pub const NAMES: [(&str, &str); 3] =
    [("Motion Graphics Template", "Title Template"), ("Essential Graphics", "Titles and Graphics"), ("Essential Sound", "Sound by Role")];

/// `text` with every whole-word `theirs` said as `ours`. Unchanged (and not copied) when no whole
/// word matches.
fn swap<'a>(text: Cow<'a, str>, theirs: &str, ours: &str) -> Cow<'a, str> {
    let whole_at = |s: &str, at: usize| {
        let before = s[..at].chars().next_back();
        let after = s[at + theirs.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    };
    if !text.match_indices(theirs).any(|(at, _)| whole_at(&text, at)) {
        return text;
    }
    let mut next = String::with_capacity(text.len());
    let mut rest = text.as_ref();
    while let Some(at) = rest.find(theirs) {
        next.push_str(&rest[..at]);
        next.push_str(if whole_at(rest, at) { ours } else { theirs });
        rest = &rest[at + theirs.len()..];
    }
    next.push_str(rest);
    Cow::Owned(next)
}

/// Every swap [`reword`] makes, in order, worked out once: [`WORDS`], [`FIT_WORDS`], then each of
/// [`NAMES`] as its plural, itself, its lowercase plural and its lowercase (the plural first, so
/// "Templates" does not keep a stray "s").
static SWAPS: std::sync::LazyLock<Vec<(Cow<'static, str>, Cow<'static, str>)>> = std::sync::LazyLock::new(|| {
    let mut all: Vec<(Cow<'static, str>, Cow<'static, str>)> = WORDS.into_iter().chain(FIT_WORDS).map(|(t, o)| (Cow::Borrowed(t), Cow::Borrowed(o))).collect();
    for (theirs, ours) in NAMES {
        let (theirs_low, ours_low) = (theirs.to_lowercase(), ours.to_lowercase());
        all.push((format!("{theirs}s").into(), format!("{ours}s").into()));
        all.push((theirs.into(), ours.into()));
        all.push((format!("{theirs_low}s").into(), format!("{ours_low}s").into()));
        all.push((theirs_low.into(), ours_low.into()));
    }
    all
});

/// `text` with [`WORDS`], [`FIT_WORDS`] and [`NAMES`] said our way, whole words only. Pure.
/// Borrowed, with nothing allocated, when no swap changes it: the case of almost every label.
pub fn reword(text: &str) -> Cow<'_, str> {
    let swaps = SWAPS.as_slice();
    // a swap whose words the text lacks changes nothing, nor do the ones after it until one hits
    let Some(first) = swaps.iter().position(|(theirs, _)| text.contains(theirs.as_ref())) else {
        return Cow::Borrowed(text);
    };
    let mut out: Cow<'_, str> = Cow::Borrowed(text);
    for (theirs, ours) in &swaps[first..] {
        out = swap(out, theirs, ours);
    }
    out
}

/// [`rename`] then [`reword`].
fn ours(text: &str) -> Cow<'_, str> {
    match rename(text) {
        Cow::Borrowed(t) => reword(t),
        Cow::Owned(t) => Cow::Owned(reword(&t).into_owned()),
    }
}

/// The renamed texts handed out so far. The translation layer returns `&str`, so a renamed text
/// has to live as long as the program; each distinct text is kept once.
static KEEP: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);

/// No more than this many texts are kept: the interface has a few dozen that carry the name. A
/// text past the limit is shown as it is.
const KEEP_MAX: usize = 2048;

/// Whether [`ours`] could change `text`: it holds our app name or one of the swapped words. A
/// plain scan, nothing allocated; most labels stop here.
fn may_change(text: &str) -> bool {
    text.contains(THEIRS) || SWAPS.iter().any(|(theirs, _)| text.contains(theirs.as_ref()))
}

/// The text kept for `text` by an earlier [`keep`], so a renamed label is worked out once.
fn kept(text: &str) -> Option<&'static str> {
    KEEP.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|map| map.get(text).copied())
}

fn keep(text: &str, renamed: String) -> Option<&'static str> {
    let mut g = KEEP.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    if let Some(s) = map.get(text) {
        return Some(s);
    }
    if map.len() >= KEEP_MAX {
        return None;
    }
    let s: &'static str = Box::leak(renamed.into_boxed_str());
    map.insert(text.to_string(), s);
    Some(s)
}

/// Translation layer hook: the text a person sees for `text`. With the skin off, or when the text
/// does not carry the name, it is `text` itself.
/// The app's translations with our name in every looked-up text: `i18n::I18N` is one of these, so
/// `tl!`, `I18N.t` and `I18N.tc` all pass through [`shown`]; everything else is the catalog's own.
pub struct Named(pub std::sync::Arc<craft::i18n::I18n>);

impl Named {
    pub fn t<'a>(&'a self, lang: craft::i18n::Lang, source: &'a str) -> &'a str {
        shown(self.0.t(lang, source))
    }

    pub fn tc<'a>(&'a self, lang: craft::i18n::Lang, context: &str, source: &'a str) -> &'a str {
        shown(self.0.tc(lang, context, source))
    }
}

impl std::ops::Deref for Named {
    type Target = craft::i18n::I18n;
    fn deref(&self) -> &craft::i18n::I18n {
        &self.0
    }
}

pub fn shown(text: &str) -> &str {
    if !crate::hyprcut::enabled() || !may_change(text) {
        return text;
    }
    if let Some(s) = kept(text) {
        return s;
    }
    match ours(text) {
        Cow::Owned(renamed) if renamed != text => keep(text, renamed).unwrap_or(text),
        _ => text,
    }
}

/// [`shown`] for a text built at run time (an error message, a status line): nothing is kept.
pub fn shown_owned(text: String) -> String {
    if !crate::hyprcut::enabled() {
        return text;
    }
    match ours(&text) {
        Cow::Owned(renamed) => renamed,
        Cow::Borrowed(_) => text,
    }
}

/// The command an AI app runs to reach Tokigami, as it is installed on this computer: `tokigami-cli`
/// where the package put it on the PATH (`packaging/tokigami/install.sh`, the AUR package), else
/// the CLI beside this editor by its full path, `tokigami-cli` when a build from source linked it
/// there, else `filmcraft-cli`. Looked up once; no drive is read, only the PATH folders.
pub fn cli() -> &'static str {
    static CLI: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CLI.get_or_init(|| {
        let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("tokigami-cli").is_file()));
        // a source build may link tokigami-cli beside filmcraft-cli: say that name
        let dir = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()));
        let beside = dir.and_then(|d| ["tokigami-cli", "filmcraft-cli"].into_iter().map(|n| d.join(n)).find(|p| p.is_file()));
        cli_named(on_path, beside.as_deref())
    })
}

/// [`cli`] from what was found. Pure.
fn cli_named(on_path: bool, beside: Option<&std::path::Path>) -> String {
    match beside {
        Some(p) if !on_path => p.display().to_string(),
        _ => "tokigami-cli".into(),
    }
}

/// [`cli`] as a sentence in a dialog says it: a path under the home folder from `~`, with a
/// break chance after each `/`, so a long path wraps at its folders inside the dialog instead of
/// running past its edge (Settings ▸ AI Integrations from a build folder, firstrun 18 Dec 2026).
fn cli_shown() -> String {
    path_shown(cli(), std::env::var("HOME").ok().as_deref())
}

/// [`cli_shown`] from the path and the home folder. Pure. The break chance is a hair space
/// (U+200A): the framework wraps a text only between words split at white space, so a zero-width
/// space, which is not white space, left the path one long word. The dialog text is not selectable.
fn path_shown(path: &str, home: Option<&str>) -> String {
    if !path.contains('/') {
        return path.to_owned();
    }
    let home = home.map(|h| h.trim_end_matches('/')).filter(|h| !h.is_empty());
    let short = match home.and_then(|h| path.strip_prefix(h)).filter(|rest| rest.starts_with('/')) {
        Some(rest) => format!("~{rest}"),
        None => path.to_owned(),
    };
    short.replace('/', "/\u{200A}")
}

/// A Settings number field's unit, short with the skin on: the field is as wide as a number, and
/// "1.000 seconds" showed as "1.000 seco", "20 milliseconds" as "20 millise" (firstrun 18 Dec
/// 2026). `unit` is the schema's English unit; the answer goes through the catalog as it did.
pub fn short_unit(unit: &'static str) -> &'static str {
    if !crate::hyprcut::enabled() {
        return unit;
    }
    short_unit_of(unit)
}

/// [`short_unit`] with the skin on. Pure.
fn short_unit_of(unit: &'static str) -> &'static str {
    match unit {
        "seconds" | "second(s)" => "s",
        "milliseconds" => "ms",
        "minute(s)" => "min",
        "Audio Time Units" => "units",
        _ => unit,
    }
}

/// Settings ▸ AI Integrations: how agents reach this window, with the CLI that is installed
/// ([`cli`]). `stock` with the skin off.
pub fn agents_reach(stock: &str) -> String {
    if !crate::hyprcut::enabled() {
        return stock.to_owned();
    }
    tlf!("AI apps on this computer can then open, edit and save films in this window through {cli} mcp, which finds the window by itself.", cli = cli_shown())
}

/// Settings ▸ AI Integrations in a window that cannot take agents: the headless way, with the CLI
/// that is installed. `stock` with the skin off.
pub fn agents_headless(stock: &str) -> String {
    if !crate::hyprcut::enabled() {
        return stock.to_owned();
    }
    tlf!("This window can't take AI agents. Run {cli} mcp --headless instead, which works without a window.", cli = cli_shown())
}

/// The window app id: ours with the skin on, else `stock`.
pub fn app_id(stock: &'static str) -> &'static str {
    if crate::hyprcut::enabled() { APP_ID } else { stock }
}

/// The window icon PNG: ours with the skin on, else `stock`.
pub fn icon_png(stock: &'static [u8]) -> &'static [u8] {
    if crate::hyprcut::enabled() { ICON_PNG } else { stock }
}

/// Menu items that lead to FilmCraft's own services (their Discord, website, repository, bug
/// tracker, online help and updater) have no place in Tokigami, skin or not (REL-25): the Help menu
/// has our site's rows instead (`hyprcut_site`). The commands stay registered, so shortcuts files
/// and upstream tests still know them; [`blocked_link`] keeps them from opening.
pub fn hidden_command(id: &str) -> bool {
    matches!(id, "help.discord" | "help.website" | "help.appPage" | "help.github" | "help.reportIssue" | "help.filmcraftHelp" | "app.checkForUpdates")
}

/// What a hidden command answers when something still runs it (a key, a control client).
pub const NOT_HERE: &str = "Tokigami does not have this command";

/// Shortcut editor hook: take the hidden commands out of the list of UI commands and give the
/// rest the label a person sees. With the skin off the list is left as it is.
pub fn relist(commands: &mut Vec<filmcraft_engine::shortcuts::CommandInfo>) {
    if !crate::hyprcut::enabled() {
        return;
    }
    commands.retain(|c| !hidden_command(&c.id));
    for c in commands {
        if let Cow::Owned(label) = ours(&c.label) {
            c.label = label;
        }
    }
}

/// `links::open` hook: true when `url` is one of FilmCraft's or ArtCraft's own addresses, skin or
/// not (REL-25), so nothing in Tokigami can send a person there (a key still bound to F1, a control
/// client, a link a craft widget draws).
pub fn blocked_link(url: &str) -> bool {
    crate::hyprcut_net::upstream(url)
}

/// The built-in shortcut sets, as the engine names them.
type Sets = Vec<(&'static str, craft::keymap::Overrides)>;

/// Keyboard Shortcuts dialog hook, on the way in: the built-in sets under the names a person sees
/// ("Hyprcut Default"), and the one in use selected under its new name. The engine keeps FilmCraft's
/// names (saved files and `shortcuts.loadPreset` use them); [`shortcut_sets_back`] undoes this on OK.
pub fn shortcut_sets(profiles: craft::keymap::Profiles, sets: Sets) -> (craft::keymap::Profiles, Sets) {
    if crate::hyprcut::enabled() { sets_named(profiles, sets, shown) } else { (profiles, sets) }
}

/// Keyboard Shortcuts dialog hook, on OK: a built-in set chosen under the name we show goes back
/// to the engine's name for it, so the engine finds it. `sets` are the engine's own.
pub fn shortcut_sets_back(profiles: Option<craft::keymap::Profiles>, sets: &craft::keymap::Builtins<'static>) -> Option<craft::keymap::Profiles> {
    let profiles = profiles?;
    Some(if crate::hyprcut::enabled() { sets_back(profiles, sets, shown) } else { profiles })
}

/// [`shortcut_sets`] with `name` as the renaming. Pure.
fn sets_named(mut profiles: craft::keymap::Profiles, sets: Sets, name: impl Fn(&'static str) -> &'static str) -> (craft::keymap::Profiles, Sets) {
    let active = sets.iter().position(|(n, _)| *n == profiles.active_name(&sets));
    let named: Sets = sets.iter().map(|(n, o)| (name(n), o.clone())).collect();
    if let Some(i) = active.filter(|&i| named[i].0 != sets[i].0) {
        let _ = profiles.select(named[i].0, &named);
    }
    (profiles, named)
}

/// [`shortcut_sets_back`] with `name` as the renaming. Pure.
fn sets_back(
    mut profiles: craft::keymap::Profiles,
    sets: &craft::keymap::Builtins<'static>,
    name: impl Fn(&'static str) -> &'static str,
) -> craft::keymap::Profiles {
    if let Some((n, _)) = sets.iter().find(|(n, _)| name(n) != *n && name(n) == profiles.active()) {
        let _ = profiles.select(n, sets);
    }
    profiles
}

/// The Keyboard Shortcuts list without the commands Hyprcut leaves out of its menus (the demo, the
/// links to FilmCraft's services). Their keys stay; they are only not listed.
pub fn shortcut_listed(c: &craft::keymap::CommandDef) -> bool {
    !crate::hyprcut::hidden_command(&c.command.id) && !hidden_command(&c.command.id)
}

/// The Settings window's Help button only for an address that is not FilmCraft's own: with the
/// skin on it would lead to their docs on GitHub, which [`blocked_link`] refuses, so no button.
pub trait HelpUnlessTheirs: Sized {
    fn help_unless_theirs(self, url: String) -> Self;
}

impl HelpUnlessTheirs for craft::ui::patterns::preferences::PreferencesWindow<'_> {
    fn help_unless_theirs(self, url: String) -> Self {
        if blocked_link(&url) { self } else { self.help(url) }
    }
}

/// About hook (`panels/about.rs`, `info()`): our name, version, who makes it and the credit to
/// FilmCraft with the licence. No ArtCraft mark, no Discord, no links. The stock page with the skin off.
pub fn about_info(stock: craft::ui::patterns::form_dialogs::AboutInfo) -> craft::ui::patterns::form_dialogs::AboutInfo {
    if !crate::hyprcut::enabled() {
        return stock;
    }
    craft::ui::patterns::form_dialogs::AboutInfo::new(
        crate::hyprcut_brand::NAME,
        format!("A video editor for Omarchy, tokigami.org. {} {CREDIT}.", crate::hyprcut_people::one_line()),
        filmcraft_time::hyprcut_app::VERSION,
    )
    .built_with(tl!("MIT OR Apache-2.0. Fonts: Inter, Noto Serif and JetBrains Mono (SIL OFL 1.1).").to_owned())
}

/// The first line of the system info a bug report carries: our version and the engine's under it.
/// Stock's line with the skin off.
pub fn version_head() -> String {
    let engine = crate::os_window::display_version();
    if crate::hyprcut::enabled() {
        format!("{} {} (engine {engine})", crate::hyprcut_brand::NAME, filmcraft_time::hyprcut_app::VERSION)
    } else {
        format!("FilmCraft {engine}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`reword`] as it was before SP-04 (a swap table built per call), for the bench only.
    fn reword_before(text: &str) -> Cow<'_, str> {
        let mut out: Cow<'_, str> = Cow::Borrowed(text);
        for (theirs, ours) in WORDS.into_iter().chain(FIT_WORDS) {
            out = swap(out, theirs, ours);
        }
        for (theirs, ours) in NAMES {
            let (theirs_low, ours_low) = (theirs.to_lowercase(), ours.to_lowercase());
            for (t, o) in [
                (format!("{theirs}s"), format!("{ours}s")),
                (theirs.into(), ours.into()),
                (format!("{theirs_low}s"), format!("{ours_low}s")),
                (theirs_low, ours_low),
            ] {
                out = swap(out, &t, &o);
            }
        }
        out
    }

    #[test]
    fn hyprcut_names_hand_back_an_unchanged_text_without_a_copy() {
        for t in ["Export", "Programming", "Remixer", "Essential Soundscape", "About"] {
            assert!(matches!(reword(t), Cow::Borrowed(_)), "{t} is not copied");
        }
        assert!(matches!(reword("Program"), Cow::Owned(_)));
    }

    /// The per-frame cost of the rename and reword on 1000 interface labels (SP-04). Run with
    /// `cargo test -p filmcraft-ui-egui --release --lib hyprcut_names_bench -- --ignored --nocapture`.
    #[test]
    #[ignore = "a micro-bench, not a check"]
    fn hyprcut_names_bench() {
        let plain = ["Export", "Ripple Delete", "Add Edit to All Tracks", "Zoom In", "Match Frame", "Audio Gain…", "Nest", "Link"];
        let named = ["Essential Sound", "Program Monitor", "About FilmCraft", "Remix Tool", "Programming"];
        let labels: Vec<String> =
            (0..1000).map(|i| if i % 100 == 0 { named[i / 100 % named.len()].to_string() } else { format!("{} {i}", plain[i % plain.len()]) }).collect();
        let rounds = 200;
        for (name, f) in [("before", reword_before as fn(&str) -> Cow<'_, str>), ("after", reword)] {
            let t = std::time::Instant::now();
            let mut n = 0usize;
            for _ in 0..rounds {
                for l in &labels {
                    n += f(std::hint::black_box(l)).len();
                }
            }
            let ns = t.elapsed().as_nanos() as f64 / (rounds * labels.len()) as f64;
            println!("hyprcut_names_bench {name}: {ns:.0} ns per label ({n})");
        }
        for l in &labels {
            assert_eq!(reword(l), reword_before(l), "the same words come out");
        }
    }

    #[test]
    fn hyprcut_names_replace_the_app_name_everywhere_in_a_text() {
        assert_eq!(rename("About FilmCraft"), "About Tokigami");
        assert_eq!(rename("FilmCraft keeps what FilmCraft's encoders write"), "Tokigami keeps what Tokigami's encoders write");
        assert!(matches!(rename("Export"), Cow::Borrowed(_)), "a text without the name is not copied");
    }

    #[test]
    fn hyprcut_names_say_our_names_for_the_three_panels() {
        assert_eq!(reword("Essential Graphics"), "Titles and Graphics");
        assert_eq!(reword("Essential Sound Setting"), "Sound by Role Setting");
        assert_eq!(reword("Export As Motion Graphics Template…"), "Export As Title Template…");
        assert_eq!(reword("Install Motion Graphics Template (.fcgt)"), "Install Title Template (.fcgt)");
        assert_eq!(reword("does not read motion graphics templates"), "does not read title templates");
        assert_eq!(reword("essentialSound.set"), "essentialSound.set", "command ids keep their words");
    }

    /// Every string literal in the interface, engine and project sources that carries one of the
    /// three names: after [`ours`] none survives. A new string in a case [`NAMES`] does not cover
    /// ("Essential sound") fails here.
    #[test]
    fn hyprcut_names_leave_none_of_the_three_names_in_shown_text() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let theirs: Vec<String> = NAMES.iter().map(|(t, _)| t.to_lowercase()).collect();
        let mut dirs: Vec<_> = ["ui-egui/src", "engine/src", "project/src"].iter().map(|d| root.join(d)).collect();
        let mut seen = 0;
        while let Some(d) = dirs.pop() {
            for p in std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    dirs.push(p);
                    continue;
                }
                if p.extension().is_none_or(|e| e != "rs") || p.ends_with("hyprcut_names.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                    // the quoted pieces of the line: every odd piece is inside a literal
                    for lit in line.split('"').skip(1).step_by(2) {
                        if !theirs.iter().any(|t| lit.to_lowercase().contains(t.as_str())) {
                            continue;
                        }
                        seen += 1;
                        let shown = ours(lit).to_lowercase();
                        assert!(!theirs.iter().any(|t| shown.contains(t.as_str())), "{}: {lit:?} still shows {shown:?}", p.display());
                    }
                }
            }
        }
        assert!(seen > 5, "the scan found the panels' strings ({seen})");
    }

    #[test]
    fn hyprcut_agents_cli_is_the_one_installed() {
        let beside = std::path::Path::new("/opt/editor/bin/filmcraft-cli");
        assert_eq!(cli_named(true, Some(beside)), "tokigami-cli", "the package's name wins when it is on the PATH");
        assert_eq!(cli_named(false, Some(beside)), beside.display().to_string(), "else the CLI beside the editor, by its path");
        assert_eq!(cli_named(false, None), "tokigami-cli");
    }

    #[test]
    fn hyprcut_settings_units_are_short_and_the_rest_kept() {
        assert_eq!(short_unit_of("milliseconds"), "ms");
        assert_eq!(short_unit_of("minute(s)"), "min");
        assert_eq!(short_unit_of("dB"), "dB", "a unit that fits stays as it is");
    }

    #[test]
    fn hyprcut_a_long_cli_path_wraps_at_its_folders() {
        let hair = '\u{200A}';
        let shown = path_shown("/home/someone/editor-src/target/release/filmcraft-cli", Some("/home/someone"));
        assert!(shown.starts_with('~'), "under the home folder it starts at ~: {shown}");
        assert_eq!(shown.replace(hair, ""), "~/editor-src/target/release/filmcraft-cli", "only break chances are added");
        assert!(shown.matches(hair).count() >= 4, "a break chance after every folder");
        assert_eq!(path_shown("/opt/tokigami/bin/tokigami-cli", Some("/home/someone")).replace(hair, ""), "/opt/tokigami/bin/tokigami-cli");
        assert_eq!(path_shown("/home/somebody/cli", Some("/home/some")).replace(hair, ""), "/home/somebody/cli", "a neighbour's folder is not home");
        assert_eq!(path_shown("tokigami-cli", Some("/home/someone")), "tokigami-cli");
    }

    #[test]
    fn hyprcut_names_call_the_program_monitor_the_preview() {
        assert_eq!(reword("Zoom Program Monitor to Fit"), "Zoom Preview to Fit");
        assert_eq!(reword("Click in the Program monitor"), "Click in the Preview");
        assert_eq!(reword("Program"), "Preview");
        assert_eq!(reword("Programming"), "Programming", "only the whole word");
        assert!(!reword("Shows the version, community links and credits in a Hyprcut window.").contains("community"));
    }

    #[test]
    fn hyprcut_names_call_remix_fit_music() {
        assert_eq!(reword("Remix Properties…"), "Fit Music to Length…");
        assert_eq!(reword("Enable Remix"), "Fit Music");
        assert_eq!(reword("Revert Remix"), "Undo Fit");
        assert_eq!(reword("Remix Tool"), "Fit Music Tool");
        assert_eq!(reword("cannot remix: too short"), "cannot fit: too short");
        assert_eq!(reword("Remixed to {seconds} s"), "Fitted to {seconds} s");
        for t in ["Remix", "Remix Tool", "Drag the edge of a music clip to remix it to the new duration at musically matching beats."] {
            assert!(!reword(t).to_lowercase().contains("remix"), "{t}");
        }
    }

    #[test]
    fn hyprcut_names_keep_the_credit_to_filmcrafts_people() {
        assert_eq!(rename("FilmCraft contributors"), "FilmCraft contributors");
        assert_eq!(rename("Made in FilmCraft by FilmCraft contributors"), "Made in Tokigami by FilmCraft contributors");
        // the menu item writes a file for FilmCraft, so it names FilmCraft (21 Dec: it read Tokigami)
        assert_eq!(rename("Save a FilmCraft Copy…"), "Save a FilmCraft Copy…");
        for credit in CREDIT_LINES.into_iter().chain([CREDIT]) {
            assert_eq!(rename(credit), credit, "the credit keeps FilmCraft's name");
        }
    }

    #[test]
    fn hyprcut_names_leave_stock_alone_with_the_skin_off() {
        // the skin is off in unit tests (only the desktop app turns it on)
        assert_eq!(shown("About FilmCraft"), "About FilmCraft");
        assert_eq!(shown_owned("FilmCraft hit an error".into()), "FilmCraft hit an error");
        // the way to FilmCraft's services is closed with the skin off too (REL-25)
        assert!(hidden_command("help.discord") && blocked_link("https://getartcraft.com"));
        assert_eq!(app_id("stock.id"), "stock.id");
    }

    #[test]
    fn hyprcut_shortcut_set_names_go_back_to_the_engines_on_ok() {
        use craft::keymap::{Overrides, Profiles};
        let ours = |n: &'static str| -> &'static str { if n == "FilmCraft Default" { "Hyprcut Default" } else { n } };
        let sets: Sets = vec![("Premiere Pro", Overrides::new()), ("FilmCraft Default", Overrides::new())];
        let mut profiles = Profiles::default();
        profiles.select("FilmCraft Default", &sets).unwrap();
        let (shown_profiles, shown_sets) = sets_named(profiles, sets.clone(), ours);
        assert!(shown_sets.iter().any(|(n, _)| *n == "Hyprcut Default") && !shown_sets.iter().any(|(n, _)| n.contains("FilmCraft")));
        assert_eq!(shown_profiles.active_name(&shown_sets), "Hyprcut Default", "the set in use is shown under our name");
        let back = sets_back(shown_profiles, &sets, ours);
        assert_eq!(back.active_name(&sets), "FilmCraft Default", "the engine gets its own name back");
    }

    #[test]
    fn hyprcut_credit_names_the_fork_and_its_licence() {
        assert!(CREDIT.contains("fork of FilmCraft") && CREDIT.contains("storytold/filmcraft") && CREDIT.contains("MIT OR Apache-2.0"));
        assert!(!APP_ID.contains("filmcraft") && !APP_ID.contains("storyteller"));
    }
}
