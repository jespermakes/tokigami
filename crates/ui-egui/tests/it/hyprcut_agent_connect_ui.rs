//! Tokigami (Jesper Makes fork): connect an agent from inside the app (agent setup, 19 Dec 2026).
//! The first outside tester clicked "no control door" in the agent panel and nothing happened.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

driver!(Driver);

/// With no agent let in, the agent panel says so, and a click on those words opens the window
/// that connects one: the steps, a copy button per agent, and nothing to turn on over control.
#[test]
fn the_warning_opens_the_connect_window() {
    filmcraft_ui_egui::hyprcut::enable();
    let (harness, tx) = launch(demo_session(), builder());
    let mut d = start(Driver { harness, tx });
    d.ok("ui.menu.invoke", json!({"id": "hyprcut.agent.toggle"}));
    d.frames(4);
    assert!(d.has("agent.connect"), "the panel's warning can be clicked");
    let before = d.ok("ui.menu.invoke", json!({"id": "hyprcut.agent.connect", "params": {"open": false}}));
    assert_eq!(before["open"], false);
    assert_eq!(before["agentsAllowed"], false, "{before}");

    d.ok("ui.click", json!({"id": "agent.connect"}));
    d.frames(4);
    let state = d.ok("ui.menu.invoke", json!({"id": "hyprcut.agent.connect", "params": {}}));
    assert_eq!(state["open"], true, "the click opened it: {state}");
    assert!(d.has("agentConnect.copy.claude"), "Claude Code's line has a copy button");
    assert!(state["agents"].as_array().is_some_and(|a| a.iter().all(|row| row["line"].as_str().is_some_and(|l| l.contains("mcp")))), "{state}");

    // Escape closes it
    d.ok("ui.key", json!({"key": "Escape"}));
    d.frames(4);
    assert_eq!(d.ok("ui.menu.invoke", json!({"id": "hyprcut.agent.connect", "params": {"open": false}}))["open"], false);
}
