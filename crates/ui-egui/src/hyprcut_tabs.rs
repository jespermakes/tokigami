//! The top bar's page tabs in the order a film is made (Jesper, 17 Dec 2026: "you would always
//! start with some recording"): Start, Record, Edit, Color, Export.
//!
//! Stock draws Import, Edit and Export as one strip; Color and Record were strips of their own
//! after it, so they read Start, Edit, Export, Color, Record. Here all five are one strip, so the
//! spacing is the strip's own. The automation keys stay `header.mode.<page>`.
//!
//! Record shows only when it earns the place (`hyprcut_record_tab`): the film uses it, its page is
//! open, or View ▸ Record Tab keeps it. Start's record tile is always there.
//!
//! Hook: one `if` in `header.rs`. Stock with the skin off.

use craft::behavior::{DisplayOrder, ItemSource, SelectionChange};
use craft::ui::contract::{CollectionEvent, Props as _, ShowCollection as _};
use craft::ui::runtime::env::with_env;
use craft::ui::style::TypeRole;
use craft::ui::tabs::{Tab, TabKind, TabStrip, TextTabLook};

use crate::FilmcraftApp;
use crate::state::Mode;

/// A page the strip names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Start,
    Record,
    Edit,
    Color,
    Export,
}

/// The tabs in order; a tab's key is its index here.
const PAGES: [Page; 5] = [Page::Start, Page::Record, Page::Edit, Page::Color, Page::Export];

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::Start => crate::hyprcut_look::start_tab(tl!("Import")),
            Page::Record => tl!("Record"),
            Page::Edit => tl!("Edit"),
            Page::Color => tl!("Color"),
            Page::Export => tl!("Export"),
        }
    }

    /// The automation key's tail, as stock's (`import`, `edit`, `export`) and ours had them.
    fn key(self) -> &'static str {
        match self {
            Page::Start => "import",
            Page::Record => "record",
            Page::Edit => "edit",
            Page::Color => "color",
            Page::Export => "export",
        }
    }
}

/// The page in use; none on Home.
fn current(app: &FilmcraftApp) -> Option<Page> {
    if crate::hyprcut_record::on(app) {
        return Some(Page::Record);
    }
    if crate::hyprcut_color::on(app) {
        return Some(Page::Color);
    }
    match app.ui.mode {
        Mode::Home => None,
        Mode::Import => Some(Page::Start),
        Mode::Edit => Some(Page::Edit),
        Mode::Export => Some(Page::Export),
    }
}

struct Pages {
    project_open: bool,
    /// The tabs drawn now, in order; a tab's key is its index here.
    pages: Vec<Page>,
}

impl DisplayOrder<usize> for Pages {
    fn len(&self) -> usize {
        self.pages.len()
    }

    fn key(&self, at: usize) -> usize {
        at
    }

    fn enabled(&self, _: usize) -> bool {
        self.project_open
    }

    /// The page's name: the strip's "…" menu lists every tab by it, and without it that menu was rows
    /// with no names (Jesper, 17 Dec 2026).
    fn text(&self, at: usize) -> Option<std::borrow::Cow<'_, str>> {
        self.pages.get(at).map(|page| page.label().into())
    }
}

impl ItemSource<usize> for Pages {}

/// Draws the page tabs and acts on a press. Returns false with the skin off, and stock draws its own.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, project_open: bool) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    let shown = current(app);
    let show_menu_bar = app.ui.show_menu_bar;
    let record = crate::hyprcut_record_tab::shown(app, ui.ctx());
    let pages = Pages { project_open, pages: PAGES.into_iter().filter(|p| *p != Page::Record || record).collect() };
    let mut strip = TabStrip::new(tl!("Mode").to_string()).kind(TabKind::Text).large();
    if let Some(at) = shown.and_then(|page| pages.pages.iter().position(|p| *p == page)) {
        strip = strip.shown(at);
    }
    let tabs = with_env(
        ui,
        |overrides| {
            overrides.values.set(TextTabLook::Faint);
        },
        |ui| {
            // The strip is as wide as its tabs whole, measured in this pass, or the room the bar leaves it when
            // that is less. `Sizing::Content` kept the width of an earlier pass, so a strip squeezed once stayed
            // squeezed: Color sat folded in a "…" beside room enough for it (Jesper, 17 Dec 2026). The menus
            // after the strip fold first; only a window too narrow for the pages folds them, into a "…" that
            // names them. The menus keep room for their own "…", as wide as the bar is high, or it lands on
            // the workspace name.
            let whole = strip_width(strip.ideal_width(ui, pages.pages.iter().map(|page| tab(*page, project_open))));
            let menus = if show_menu_bar { ui.available_height() } else { 0.0 };
            let width = whole.min((ui.available_width() - menus).max(0.0));
            ui.allocate_ui_with_layout(egui::vec2(width, ui.available_height()), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                strip.show_items(ui, &pages, &mut |at, _| tab(pages.pages[(*at).min(pages.pages.len() - 1)], project_open))
            })
            .inner
        },
    );
    let pressed = tabs.response.events.into_iter().find_map(|event| match event {
        CollectionEvent::Selection { change: SelectionChange::Set(keys), .. } => keys.into_iter().last(),
        _ => None,
    });
    if let Some(at) = pressed
        && project_open
    {
        let page = pages.pages[at.min(pages.pages.len() - 1)];
        if shown != Some(page) {
            go(app, ui.ctx(), page);
        }
    }
    true
}

/// The tab of `page`; disabled, with a tooltip that says why, while no project is open.
fn tab(page: Page, project_open: bool) -> Tab<'static> {
    let label = page.label();
    let tab = Tab::new(label.to_string()).text_role(TypeRole::BodyLarge).automation_key(format!("header.mode.{}", page.key()));
    if project_open { tab } else { tab.enabled(false).tooltip(tlf!("{name}: open or create a project first", name = label)) }
}

/// The strip's width for tabs whose whole width is `ideal`: rounded up, with a point per tab over for the
/// rounding of each tab's place at a fractional scale, so a bar with room shows every page whole and no
/// "…".
fn strip_width(ideal: f32) -> f32 {
    ideal.ceil() + PAGES.len() as f32
}

fn go(app: &mut FilmcraftApp, ctx: &egui::Context, page: Page) {
    let mode = match page {
        Page::Record => return crate::hyprcut_record::set_open(app, true),
        Page::Color => return crate::hyprcut_color::open(app, ctx),
        Page::Start => Mode::Import,
        Page::Edit => Mode::Edit,
        Page::Export => Mode::Export,
    };
    // Edit, pressed from Color, returns to the workspace Color was opened from; any of these leaves Record.
    crate::hyprcut_color::mode_pressed(app, ctx, mode);
    app.set_mode(mode);
}
