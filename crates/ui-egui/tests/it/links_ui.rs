//! Headless UI test of the community links: Help menu commands, the header, the About dialog and
//! the Home (Import) screen. Hyprcut fork: none of them leads to FilmCraft's or ArtCraft's servers.
//!
//! Set `FILMCRAFT_UI_SNAPSHOT_DIR=<dir>` to also render the window offscreen with wgpu and write
//! `links-*.png` there; without it no GPU is needed.

use crate::support::{Drive, Launch, builder, demo_session, driver, save_snapshot, with_snapshots};
use filmcraft_ui_egui::links;
use serde_json::json;

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        Self::open(demo_session(), with_snapshots(builder()))
    }
    fn snapshot(&mut self, name: &str) {
        save_snapshot(self, 2, &format!("links-{name}.png"));
    }
}

/// Hyprcut fork (REL-25): with the skin off (as in every test) no FilmCraft or ArtCraft address is
/// shown or reachable. The Help menu has the tokigami.org rows in place of stock's links, whose
/// commands answer that Tokigami does not have them; no header Discord button and no Home footer;
/// About links only to Tokigami.
#[test]
fn community_links_everywhere() {
    let upstream = filmcraft_ui_egui::hyprcut_net::upstream;
    let mut d = Driver::demo();
    // Stock's link commands still exist (keys, scripts) but open nothing.
    for (id, _, url) in links::ALL {
        assert!(!upstream(url), "{id} leads to {url}");
        let r = d.call("engine.execute", json!({"command": id, "params": {}}));
        assert_ne!(r["ok"], json!(true), "{id} answers that Tokigami does not have it: {r}");
    }
    // Help menu rows (the menu model): no stock link row, our site's rows with their addresses.
    let menu = d.ok("ui.menu.list", json!({}));
    let rows = menu.as_array().expect("the menu rows");
    for (id, _, _) in links::ALL {
        assert!(!rows.iter().any(|row| row["id"] == id), "Help menu leaves out {id}");
    }
    assert!(!rows.iter().any(|row| row["id"] == "app.checkForUpdates"), "no updater row");
    for (id, _, _) in filmcraft_engine::hyprcut_site::HELP {
        let row = rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("Help menu lists {id}"));
        assert!(row["tooltip"].as_str().is_some_and(|t| t.starts_with(filmcraft_engine::hyprcut_site::BASE)), "{id}: {row}");
    }
    assert!(!rows.iter().any(|row| row["tooltip"].as_str().is_some_and(upstream)), "no row shows their address");
    // Header: no Discord button.
    assert!(d.ids("header.discord").is_empty());
    d.snapshot("header");
    // About dialog (the framework's): only our addresses, read from its access tree by their labels.
    d.ok("engine.execute", json!({"command": "app.about", "params": {}}));
    d.frames(3);
    {
        use egui_kittest::kittest::Queryable as _;
        for (label, url) in [
            ("Tokigami website", links::DISCORD),
            ("tokigami.org", links::WEBSITE),
            ("Tokigami manual", links::APP_PAGE),
            ("Source code on GitHub", links::GITHUB),
            ("Report an issue", links::ISSUES),
        ] {
            assert!(!upstream(url), "{label} leads to {url}");
            d.harness.query_by_label(label).unwrap_or_else(|| panic!("About lists {label}")).click();
            crate::support::step(&mut d.harness, |_| {});
            let output = craft::ui::runtime::frame::take_output(&d.harness.ctx);
            assert!(
                output.opened.iter().any(|request| matches!(request, craft::ui::runtime::open::OpenRequest::Url { url: target, .. } if target == url)),
                "{label} opens {url}"
            );
        }
        for theirs in ["getartcraft.com", "FilmCraft on getartcraft.com", "Join the ArtCraft Discord"] {
            assert!(d.harness.query_by_label(theirs).is_none(), "About does not show {theirs}");
        }
    }
    d.snapshot("about");
    d.ok("ui.key", json!({"key": "Escape"}));
    d.frames(3);
    assert!(d.harness.state().dialog.is_none(), "Escape closes About");
    // Home: no community footer.
    d.ok("engine.execute", json!({"command": "mode.home", "params": {}}));
    d.frames(3);
    assert!(d.ids("home.link.").is_empty(), "{:?}", d.ids("home.link."));
    d.snapshot("home");
}

#[test]
fn system_info_copies_a_report_for_bug_filing() {
    use egui_kittest::kittest::Queryable as _;
    let mut d = Driver::demo();
    let menu = d.ok("ui.menu.list", json!({}));
    assert!(menu.as_array().unwrap().iter().any(|row| row["id"] == "help.systemInfo"));
    let response = d.ok("engine.execute", json!({"command": "help.systemInfo", "params": {}}));
    assert_eq!(response["dialog"], "systemInfo");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while d.ids("systemInfo.copy").is_empty() {
        assert!(std::time::Instant::now() < deadline, "the system report never became ready");
        std::thread::yield_now();
        d.frames(1);
    }
    let copy = d.harness.query_by_label("Copy").expect("the Copy button is visible");
    copy.click();
    d.frames(3);
    let copied = craft::ui::runtime::commands::ClipboardHandle::of(&d.harness.ctx).read_text().unwrap().unwrap();
    // The report opens with the build it describes, and states the architecture it was built for.
    assert!(copied.lines().next().is_some_and(|header| header.contains(filmcraft_ui_egui::os_window::display_version())), "{copied}");
    assert!(copied.contains(std::env::consts::ARCH));
    // One fact per line, and the report says what it is: never a bare value.
    assert!(copied.lines().count() >= 4 && copied.lines().skip(1).all(|line| line.contains(": ")), "{copied}");
    // The command's report and the dialog's copy are one report, and says each fact once.
    assert_eq!(copied, response["report"].as_str().expect("the command answers with the report"));
    // On desktop the worker's snapshot is in it: the system's own name for itself, which the build's constants lack.
    if let Some(system) = craft::platform::diagnostics::collect(Default::default()) {
        let named = copied.lines().filter(|line| line.split_once(": ").is_some_and(|(_, value)| value == system.os)).count();
        assert_eq!(named, 1, "the system's name is one line of the report: {copied}");
    }
    let labels: Vec<&str> = copied.lines().skip(1).filter_map(|line| line.split_once(": ").map(|(label, _)| label)).collect();
    let unique: std::collections::BTreeSet<&str> = labels.iter().copied().collect();
    assert_eq!(labels.len(), unique.len(), "no fact is listed twice: {copied}");
}
