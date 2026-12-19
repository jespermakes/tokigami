//! Hyprcut's own workspace (SPEC-v2 A.7): Jesper's layout, and the one a new data folder opens in.
//!
//! Top row: the media panel with the drive browser as a tab beside it (no Libraries tab: it only
//! says "coming in a later milestone", dropped 19 Dec 2026), Source,
//! Program, and Effects with Color Grading on the right. The Timeline takes the whole width below
//! and more than half the height. This is the layout Jesper picked on his editing machine on 15 Dec 2026 ("the
//! huge timeline at the bottom half"); every tab shows its whole name at his screen size.
//!
//! It is an ordinary saved workspace named `Tokigami` (`Hyprcut` before 16 Dec 2026, renamed in
//! place at start), added to the workspace list at start when it
//! is not there; a copy he saved is never replaced. The built-in workspaces and `dock.rs` are
//! untouched. One hook, in `FilmcraftApp::new`.

use craft_behavior::dock::{Node, SplitSize};
use craft_behavior::flow::Axis;

use crate::dock::{Layout, PanelKind, SavedWorkspace, WorkspacePrefs};

/// The workspace's name in Window ▸ Workspaces.
pub const NAME: &str = "Tokigami";

/// What the workspace was called before the app was renamed Tokigami (16 Dec 2026). A data folder
/// that has it gets it renamed in place at start, so his saved copy stays the one in use.
const OLD_NAME: &str = "Hyprcut";

/// The share of the dock's height the top row takes; the Timeline's row gets the rest.
const TOP_ROW: f32 = 0.44;
/// Tools keeps the width the built-in workspaces give it (`dock.rs`). The meters get 40 points
/// more than there (116), which is what their tab needs to show its whole name, `meters`.
const TOOLS_WIDTH: f32 = 64.0;
const METERS_WIDTH: f32 = 156.0;

fn tabs(panels: &[PanelKind]) -> Node<PanelKind> {
    Node::tabs(panels.to_vec(), 0)
}

fn beside(size: SplitSize, a: Node<PanelKind>, b: Node<PanelKind>) -> Node<PanelKind> {
    Node::split(Axis::X, size, a, b)
}

/// The layout itself.
pub fn layout() -> Layout {
    use PanelKind::*;
    use SplitSize::Ratio;
    let top = beside(
        Ratio(0.23),
        tabs(&[Project, MediaBrowser]),
        beside(Ratio(0.72), beside(Ratio(0.46), tabs(&[Source, EffectControls]), tabs(&[Program])), tabs(&[Effects, LumetriColor])),
    );
    let bottom =
        beside(SplitSize::FixedFirst(TOOLS_WIDTH), tabs(&[Tools]), beside(SplitSize::FixedSecond(METERS_WIDTH), tabs(&[Timeline]), tabs(&[AudioMeters])));
    Layout::new(Some(Node::split(Axis::Y, Ratio(TOP_ROW), top, bottom)), Vec::new())
}

/// A click on a caption shows its editor (text, times, style: the Properties panel) in the right
/// column, as a tab beside Effects and Color Grading. Stock opens Properties only from the Window
/// menu, and over the Program monitor; his layout has no Properties tab, so a click on a caption
/// showed nothing to edit (15 Dec 2026). Stock with the skin off. One hook, in
/// `panels/timeline_captions.rs`.
pub fn show_caption_editor(app: &mut crate::FilmcraftApp) {
    use crate::dock::LayoutExt;
    if !crate::hyprcut::enabled() {
        return;
    }
    if !app.ui.dock.contains(&PanelKind::Properties) {
        // never over the Program monitor: beside Effects, else Color Grading, else Source
        let near = [PanelKind::Effects, PanelKind::LumetriColor].into_iter().find(|k| app.ui.dock.contains(k)).unwrap_or(PanelKind::Source);
        app.ui.dock.open_near(PanelKind::Properties, near);
    }
    app.show_panel(PanelKind::Properties);
}

/// The workspaces as read at start, with ours among them. A data folder with no workspaces yet
/// (`loaded` is empty: no file, or nothing in it) opens in it. A folder that has any is left as it
/// is: its workspace in use and remembered layout stay, and `Tokigami` is only added to the list
/// when it is not there. Stock with the skin off.
pub fn at_start(loaded: WorkspacePrefs) -> WorkspacePrefs {
    if !crate::hyprcut::enabled() {
        return loaded;
    }
    with_ours(loaded)
}

/// Rename the workspace saved under the old name to [`NAME`], with the workspace in use and the
/// remembered layout that point at it. Left alone when a workspace called [`NAME`] already exists.
fn renamed(mut prefs: WorkspacePrefs) -> WorkspacePrefs {
    if prefs.saved.iter().any(|saved| saved.name == NAME) {
        return prefs;
    }
    for saved in prefs.saved.iter_mut().filter(|saved| saved.name == OLD_NAME) {
        saved.name = NAME.to_string();
    }
    if prefs.current == OLD_NAME {
        prefs.current = NAME.to_string();
    }
    if let Some(last) = prefs.last.as_mut().filter(|last| last.name == OLD_NAME) {
        last.name = NAME.to_string();
    }
    prefs
}

fn with_ours(prefs: WorkspacePrefs) -> WorkspacePrefs {
    let fresh = prefs == WorkspacePrefs::default();
    let mut prefs = renamed(prefs);
    if !prefs.saved.iter().any(|saved| saved.name == NAME) {
        match SavedWorkspace::new(NAME, &layout()) {
            Ok(ours) => prefs.saved.push(ours),
            Err(error) => {
                log::warn!("the {NAME} workspace could not be built: {error}");
                return prefs;
            }
        }
    }
    if fresh {
        prefs.current = NAME.to_string();
    }
    prefs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock;

    /// Every group of `node` with the share of the dock it gets, as `(panels, x, y, width, height)`
    /// in 0..1. Fixed-size splits (Tools, the meters) count as no width: they only make their
    /// neighbour narrower, which no check here depends on.
    fn groups(node: &Node<PanelKind>, at: [f32; 4], out: &mut Vec<(Vec<PanelKind>, [f32; 4])>) {
        match node {
            Node::Split { axis, size, first, second, .. } => {
                let share = match size {
                    SplitSize::Ratio(r) => *r,
                    SplitSize::FixedFirst(_) => 0.0,
                    _ => 1.0,
                };
                let [x, y, w, h] = at;
                let (a, b) = match axis {
                    Axis::X => ([x, y, w * share, h], [x + w * share, y, w * (1.0 - share), h]),
                    Axis::Y => ([x, y, w, h * share], [x, y + h * share, w, h * (1.0 - share)]),
                    _ => panic!("a split is side by side or stacked"),
                };
                groups(first, a, out);
                groups(second, b, out);
            }
            Node::Tabs { panels, .. } => out.push((panels.clone(), at)),
            _ => {}
        }
    }

    fn placed() -> Vec<(Vec<PanelKind>, [f32; 4])> {
        let mut out = Vec::new();
        groups(layout().root.as_ref().expect("a root"), [0.0, 0.0, 1.0, 1.0], &mut out);
        out
    }

    fn group_of(panel: PanelKind) -> (Vec<PanelKind>, [f32; 4]) {
        placed().into_iter().find(|(panels, _)| panels.contains(&panel)).unwrap_or_else(|| panic!("{panel:?} is in the layout"))
    }

    #[test]
    fn the_layout_has_effects_and_colour_top_right_and_a_timeline_of_half_the_height() {
        layout().validate().unwrap();
        let (_, timeline) = group_of(PanelKind::Timeline);
        assert!(timeline[3] >= 0.5, "the Timeline keeps at least half the height: {timeline:?}");
        let (effects, at) = group_of(PanelKind::Effects);
        assert!(effects.contains(&PanelKind::LumetriColor), "Color Grading sits with Effects: {effects:?}");
        assert_eq!(effects.first(), Some(&PanelKind::Effects), "Effects is the tab shown");
        assert!(at[1] == 0.0 && (at[0] + at[2] - 1.0).abs() < 1e-5, "top right: {at:?}");
        // it is above the Timeline, not beside it: the Timeline has the full width of its row
        assert!(at[1] + at[3] <= timeline[1] + 1e-5);
        assert!(placed().iter().all(|(panels, _)| !panels.contains(&PanelKind::Libraries)), "no stub Libraries tab");
        for core in [PanelKind::Program, PanelKind::Source, PanelKind::Project, PanelKind::Tools, PanelKind::AudioMeters] {
            group_of(core);
        }
    }

    #[test]
    fn a_new_data_folder_opens_in_it_and_an_old_one_keeps_what_it_had() {
        let fresh = with_ours(WorkspacePrefs::default());
        assert_eq!(fresh.current, NAME);
        assert_eq!(dock::find(&fresh.clone().into_set(&dock::builtin_set()), &fresh.current).as_deref(), Some(NAME), "the launch code finds it by name");
        assert_eq!(dock::saved_docking(&fresh, NAME), layout(), "and reads our layout back, not the Editing fallback");

        // a folder in use: on Editing, with a remembered layout and a workspace of his own
        let mine = SavedWorkspace::new("Mine", &dock::workspace("Color")).unwrap();
        let last = SavedWorkspace::new("Editing", &dock::workspace("Audio")).unwrap();
        let old = WorkspacePrefs { saved: vec![mine.clone()], current: "Editing".into(), last: Some(last.clone()), ..WorkspacePrefs::default() };
        let kept = with_ours(old);
        assert_eq!(kept.current, "Editing");
        assert_eq!(kept.last, Some(last));
        assert_eq!(kept.saved.first(), Some(&mine));
        assert!(dock::names(&kept.clone().into_set(&dock::builtin_set())).iter().any(|name| name == NAME), "ours is offered in the list");

        // a Tokigami workspace he changed and saved is not replaced
        let his = SavedWorkspace::new(NAME, &dock::workspace("Assembly")).unwrap();
        let changed = with_ours(WorkspacePrefs { saved: vec![his.clone()], current: NAME.into(), last: None, ..WorkspacePrefs::default() });
        assert_eq!(changed.saved, vec![his]);
    }

    #[test]
    fn his_saved_hyprcut_workspace_becomes_tokigami_and_stays_in_use() {
        let his = SavedWorkspace::new(OLD_NAME, &dock::workspace("Assembly")).unwrap();
        let last = SavedWorkspace::new(OLD_NAME, &dock::workspace("Audio")).unwrap();
        let old = WorkspacePrefs { saved: vec![his.clone()], current: OLD_NAME.into(), last: Some(last.clone()), ..WorkspacePrefs::default() };
        let moved = with_ours(old);
        assert_eq!(moved.current, NAME, "the one in use follows the new name");
        assert_eq!(moved.saved.len(), 1, "no second workspace beside his");
        assert_eq!(moved.saved[0].layout, his.layout, "his layout is kept, not ours");
        assert_eq!(moved.saved[0].name, NAME);
        assert_eq!(moved.last.as_ref().map(|l| (l.name.as_str(), &l.layout)), Some((NAME, &last.layout)));
        assert!(!dock::names(&moved.clone().into_set(&dock::builtin_set())).iter().any(|name| name == OLD_NAME));
    }

    #[test]
    fn with_the_skin_off_nothing_is_added() {
        // the library's tests never turn the skin on
        assert!(!crate::hyprcut::enabled());
        assert_eq!(at_start(WorkspacePrefs::default()), WorkspacePrefs::default());
    }
}
