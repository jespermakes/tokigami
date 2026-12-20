//! Hyprcut (Jesper Makes fork): our timeline wheel zoom and dialog keys, through the real panels.

use crate::support::{Drive, builder, demo_session, driver, f32x4, launch, rect_of, start};
use serde_json::json;

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        filmcraft_ui_egui::hyprcut::enable();
        let (harness, tx) = launch(demo_session(), builder());
        start(Driver { harness, tx })
    }

    fn view(&mut self) -> (f64, f64) {
        let v = &self.app().ui.timeline.time;
        (v.start.seconds(), v.points_per_second)
    }

    fn wheel(&mut self, at: egui::Pos2, dy: f32, modifiers: egui::Modifiers) {
        self.harness.input_mut().events.push(egui::Event::PointerMoved(at));
        self.frames(1);
        self.harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers,
        });
        self.frames(5);
    }
}

/// Ctrl+wheel and Alt+wheel over the clips zoom, and the playhead lands in the middle of the
/// view, wherever the pointer is (stock zooms about the pointer, or scrolls on Ctrl).
#[test]
fn hyprcut_wheel_zoom_puts_the_playhead_in_the_middle() {
    let mut d = Driver::demo();
    let [x, y, w, h] = f32x4(d.expect_rect("timeline.tracks"));
    for modifiers in [egui::Modifiers::COMMAND, egui::Modifiers::ALT] {
        // the whole film in view, the playhead in its middle: room to centre it after a zoom in
        let length = d.app().session.active_sequence().map_or(0.0, |s| s.duration().seconds());
        assert!(length > 1.0, "the demo film has a length");
        d.exec("playhead.set", json!({"seconds": length / 2.0}));
        let v = &mut d.app().ui.timeline.time;
        v.start = filmcraft_time::Tick::from_seconds_f64(0.0);
        v.points_per_second = f64::from(w) / length;
        d.frames(3);
        let before = d.view();
        // near the left edge, far from where the playhead will go
        d.wheel(egui::pos2(x + w * 0.1, y + h / 2.0), 60.0, modifiers);
        let (start, pps) = d.view();
        assert!(pps > before.1, "{modifiers:?}: a turn up zooms in ({} to {pps})", before.1);
        let px = (d.app().session.playhead().seconds() - start) * pps;
        assert!((px - f64::from(w) / 2.0).abs() < 2.0, "{modifiers:?}: the playhead sits in the middle: {px} of {w}");
    }
}

impl Driver {
    /// The key (author id) of the access node with key focus.
    fn focused_key(&self) -> Option<String> {
        use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
        self.harness.query(By::new().predicate(|n| n.is_focused())).and_then(|n| n.accesskit_node().author_id().map(str::to_owned))
    }
}

/// A dialog opens with its default button focused, and Left and Right walk its button row and
/// wrap around (Jesper, 15 Dec 2026: every dialog answered from the keyboard).
#[test]
fn hyprcut_dialog_buttons_answer_left_and_right() {
    let mut d = Driver::demo();
    d.menu("sequence.settings");
    d.frames(6);
    assert_eq!(d.focused_key().as_deref(), Some("sequenceSettings.ok"), "OK is the default");
    for (key, then) in [("Left", "sequenceSettings.cancel"), ("Left", "sequenceSettings.ok"), ("Right", "sequenceSettings.cancel")] {
        d.ok("ui.key", json!({"key": key}));
        d.frames(3);
        assert_eq!(d.focused_key().as_deref(), Some(then), "{key}");
    }
}

/// Our painted parts are in the access tree and `ui.click {id}` presses them: Sort, a button the
/// kits row registers by its rect, answers on the status line (the demo has nothing loose).
#[test]
fn hyprcut_a_click_by_id_presses_our_parts() {
    let mut d = Driver::demo();
    d.frames(3);
    assert!(d.has("project.sortBins"), "Sort is listed");
    let before = d.app().ui.status.clone();
    d.click("project.sortBins");
    d.frames(3);
    let after = d.app().ui.status.clone();
    assert!(after != before && after.to_lowercase().contains("sort"), "Sort answered: {after:?}");
}

/// A kind tab, clicked by id, shows that kind's bin (it says so in its name).
#[test]
fn hyprcut_a_kind_tab_shows_its_bin() {
    let mut d = Driver::demo();
    d.frames(3);
    d.click("project.kind.Footage");
    d.frames(3);
    let label = d.find_element("project.kind.Footage").map(|e| e["label"].to_string()).unwrap_or_default();
    assert!(label.contains("shown"), "Footage is lit: {label}");
}

/// The share of the pixels inside the icon square at the centre of `rect` that are ink, and
/// whether its middle is ink: ink is a pixel far from the button's own background (its corner).
fn ink_of(img: &image::RgbaImage, rect: [f64; 4], icon: f64) -> (f64, bool) {
    let (cx, cy) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    let px = |x: f64, y: f64| *img.get_pixel(x.round() as u32, y.round() as u32);
    let bg = px(rect[0] + 1.0, rect[1] + 1.0);
    let ink = |x: f64, y: f64| {
        let p = px(x, y);
        (0..3).map(|c| (i32::from(p[c]) - i32::from(bg[c])).abs()).sum::<i32>() > 120
    };
    let (mut inked, mut all) = (0, 0);
    let half = icon / 2.0;
    let mut y = cy - half;
    while y < cy + half {
        let mut x = cx - half;
        while x < cx + half {
            all += 1;
            inked += usize::from(ink(x, y));
            x += 1.0;
        }
        y += 1.0;
    }
    let middle = [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)].iter().any(|(dx, dy)| ink(cx + dx, cy + dy));
    (inked as f64 / all as f64, middle)
}

/// The header keeps our two icons (lost once in the 16 Dec upstream merge, when upstream's SVG
/// header took over): the agent button is the filled robot head, so it carries more ink than the
/// outlined Search beside it, and full screen is four corners with an empty middle, not two arrows
/// crossing it.
#[test]
fn hyprcut_header_keeps_the_robot_and_the_four_corners() {
    filmcraft_ui_egui::hyprcut::enable();
    let (harness, tx) = launch(demo_session(), builder().wgpu().with_pixels_per_point(1.0));
    let mut d = start(Driver { harness, tx });
    d.frames(3);
    let (agent, search, full) = (d.expect_rect("header.agent"), d.expect_rect("header.search"), d.expect_rect("header.fullscreen"));
    let img = d.harness.render().expect("wgpu render");
    let icon = agent[3].min(agent[2]) * 0.6;
    let (robot, _) = ink_of(&img, agent, icon);
    let (lens, _) = ink_of(&img, search, icon);
    assert!(robot > lens * 1.7, "the agent icon is the filled robot: ink {robot:.2} against Search's {lens:.2}");
    let (corners, middle) = ink_of(&img, full, icon);
    assert!(corners > 0.0 && !middle, "full screen is four corners with an empty middle (ink {corners:.2}, middle inked: {middle})");
}

/// The page tabs show whole in a wide bar, and stay clear of the bar's end in a narrow one: a strip
/// sized by an earlier pass kept Color folded into a "…" beside room enough for it, a button that
/// opened a menu of blank rows (Jesper, 17 Dec 2026); a strip that ignores the bar's room runs under
/// the workspace switcher.
#[test]
fn hyprcut_page_tabs_take_the_room_they_need_and_no_more() {
    filmcraft_ui_egui::hyprcut::enable();
    let pages = ["import", "record", "edit", "color", "export"];
    let (harness, tx) = launch(demo_session(), builder().with_size(egui::vec2(700.0, 900.0)));
    let mut d = start(Driver { harness, tx });
    // the Record tab shows only for a film that uses Record (the demo has no box) or by the View toggle: keep it, so all five are measured
    d.exec("hyprcut.recordTab", json!({"show": true}));
    for project_open in [true, false] {
        if !project_open {
            d.exec("file.closeProject", json!({"force": true}));
        }
        d.harness.set_size(egui::vec2(700.0, 900.0));
        d.frames(6);
        let end = d.expect_rect("header.workspaceName")[0];
        for page in pages {
            if let Some([x, _, w, _]) = d.element_rect(&format!("header.mode.{page}")) {
                assert!(x + w <= end, "project open {project_open}: narrow, the {page} tab ends before the workspace switcher ({} > {end})", x + w);
            }
        }
        d.harness.set_size(egui::vec2(1600.0, 900.0));
        d.frames(6);
        let missing: Vec<&str> = pages.into_iter().filter(|page| !d.has(&format!("header.mode.{page}"))).collect();
        assert!(missing.is_empty(), "project open {project_open}: wide, every page tab shows; {missing:?} stayed folded");
    }
}

/// SITE-1: the Help rows and `hyprcut.site.open` hand their tokigami.org page to the link route
/// (the harness's opener starts no browser), each Help row says its address, and a step tile's
/// "?" on Start opens that step's page.
#[test]
fn hyprcut_site_links_open_their_own_page() {
    use filmcraft_engine::hyprcut_site as site;
    let mut d = Driver::demo();
    d.frames(3);
    let rows = d.ok("ui.menu.list", json!({}));
    let rows = rows.as_array().expect("the menu rows").clone();
    for (id, _, key) in site::HELP {
        let url = site::url(key).expect("a page");
        let row = rows.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("Help lists {id}"));
        assert_eq!(row["tooltip"], json!(url), "{id}'s row says its address");
        let r = d.exec(id, json!({}));
        assert_eq!((r["url"].clone(), r["opened"].clone()), (json!(url), json!(true)), "{id}");
        assert!(d.app().ui.status.contains(&url), "{id}: the status says what opened");
    }
    let r = d.exec(site::OPEN, json!({"page": "record"}));
    assert_eq!(r["url"], json!(site::url("record")));
    let bad = d.call("engine.execute", json!({"command": site::OPEN, "params": {"page": "nope"}}));
    assert_ne!(bad["ok"], json!(true), "an unknown page is an error");
    // Start with the steps open: each tile has its "?", and a click opens the step's own page
    d.exec("mode.home", json!({}));
    d.exec("hyprcut.start.steps", json!({"open": true}));
    d.frames(4);
    for key in ["record", "vocut", "roughcut", "manual", "agents", "start"] {
        assert!(d.has(&format!("site.{key}")), "Start links to {key}");
    }
    d.app().ui.status.clear();
    d.click("site.vocut");
    d.frames(3);
    let url = site::url("vocut").expect("a page");
    assert!(d.app().ui.status.contains(&url), "the VO cut tile's ? opens the VO cut page: {:?}", d.app().ui.status);
}

/// Whether rect `inner` lies within `outer` (both `[x, y, w, h]`), give or take a point.
fn inside(outer: [f64; 4], inner: [f64; 4]) -> bool {
    inner[0] >= outer[0] - 1.0
        && inner[1] >= outer[1] - 1.0
        && inner[0] + inner[2] <= outer[0] + outer[2] + 1.0
        && inner[1] + inner[3] <= outer[1] + outer[3] + 1.0
}

/// Whether two `[x, y, w, h]` rects overlap by more than a point each way.
fn cross(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] + a[2] > b[0] + 1.0 && b[0] + b[2] > a[0] + 1.0 && a[1] + a[3] > b[1] + 1.0 && b[1] + b[3] > a[1] + 1.0
}

/// A window as low and narrow as a 1280x800 laptop's.
fn laptop() -> Driver {
    filmcraft_ui_egui::hyprcut::enable();
    let (harness, tx) = launch(demo_session(), builder().with_size(egui::vec2(1182.0, 738.0)));
    start(Driver { harness, tx })
}

/// On a laptop-sized window the project panel's kind tabs wrap to a second row instead of
/// running under the next panel.
#[test]
fn hyprcut_kind_tabs_stay_in_a_narrow_project_panel() {
    let mut d = laptop();
    d.frames(3);
    let panel = d.expect_rect("panel.Project");
    let tabs = d.elements("project.kind.");
    assert!(tabs.len() >= 6, "{tabs:?}");
    for tab in &tabs {
        let r = rect_of(tab);
        assert!(inside(panel, r), "{} {r:?} runs out of the project panel {panel:?}", tab["id"]);
    }
}

/// Start on a laptop-sized window with its steps open: the page scrolls, so the steps never run
/// under the status bar and the credit sits under them, not over the first card.
#[test]
fn hyprcut_start_scrolls_on_a_low_window() {
    let mut d = laptop();
    d.exec("mode.home", json!({}));
    d.exec("hyprcut.start.steps", json!({"open": true}));
    // a line in the status bar, so its rect is listed
    d.app().ui.status = "ready".into();
    d.frames(6);
    let window = [0.0, 0.0, 1182.0, 738.0];
    let status = d.expect_rect("status.text");
    let page: Vec<_> = d.elements("home.").into_iter().chain(d.elements("site.")).collect();
    assert!(page.iter().any(|e| e["id"] == "home.drop"), "Start is shown");
    for e in &page {
        let r = rect_of(e);
        assert!(inside(window, r) && !cross(r, status), "{} {r:?} runs past the page", e["id"]);
    }
    let named = |prefix: &str| page.iter().filter(|e| e["id"].as_str().is_some_and(|i| i.starts_with(prefix))).map(rect_of).collect::<Vec<_>>();
    for card in named("home.workflow.") {
        assert!(named("home.credit.").iter().all(|c| !cross(card, *c)), "the credit is drawn over a step card {card:?}");
    }
    // the agent's bar, past the window's foot, scrolls into view
    d.harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(591.0, 400.0)));
    d.frames(1);
    d.harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    d.frames(8);
    let agent = d.expect_rect("home.workflow.agent");
    assert!(inside(window, agent) && !cross(agent, status), "the agent's bar scrolls into view: {agent:?}");
}

/// An idle editor sleeps: with the film open and nothing moving, the UI asks for no frame soon.
/// The Program monitor's fitted time strip was handed a view over its whole width, fitted itself
/// to the width less its zoom bar, and eased its zoom between the two in every pass, so an idle
/// window repainted at the screen's rate (85% of a laptop core; `hyprcut_strip_fit`).
#[test]
fn hyprcut_an_idle_film_asks_for_no_frames() {
    let mut d = Driver::demo();
    // motion on, as in the app (the harness runs with it off, where an ease jumps to its end)
    d.harness.ctx.all_styles_mut(|s| s.animation_time = 1.0 / 12.0);
    assert!(d.harness.ctx.global_style().animation_time > 0.0, "motion is on");
    let mut idle = 0;
    for _ in 0..120 {
        d.frames(1);
        if d.harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay >= std::time::Duration::from_millis(100) {
            idle += 1;
            if idle == 3 {
                break;
            }
        } else {
            idle = 0;
        }
    }
    assert!(idle == 3, "the idle editor kept asking for frames");
}
