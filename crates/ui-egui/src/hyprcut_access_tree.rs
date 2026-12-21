//! Tokigami: the access tree only while someone reads it (Jesper Makes fork, 19 Dec 2026).
//!
//! Stock builds the AccessKit tree on every pass once the editor has a control channel, because
//! `ui.click {id}`, `ui.elements`, `ui.texts` and screenshot regions read it (`drain_control`, and
//! craft's `ControlChannel::poll_input` at the end of every pass). Our launcher always opens one
//! (`--control 9886`, for the agent), so every frame of the editor built an access node for every
//! clip: on the 2084-clip lamp film about a quarter of each UI pass
//! (our design notes on the load meter, 19 Dec 2026).
//!
//! Here the tree is built when one of these reads it:
//!
//! - **the desktop's accessibility** (a screen reader): while the session's AT-SPI bus says
//!   `org.a11y.Status.IsEnabled`, the same switch AccessKit's own Linux adapter goes by, the tree
//!   is on, as stock. A worker reads the switch every [`DESKTOP_POLL_S`]; the UI thread never asks
//!   the bus. Off Linux it counts as on: stock.
//! - **an agent**: while a `ui.*` request needs it and for [`WARM_S`] after the last one. A `ui.*`
//!   request that finds it cold stays first in the queue ([`ready`]) until a pass with the tree
//!   has settled, so it reads the tree it would have read before.
//!
//! `HYPRCUT_ACCESS_TREE=always` gives stock. Hooks: `app/control.rs` (three lines).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use craft::automation::ControlRequest;
use craft::ui::runtime::windows::WindowHost;
use egui::ViewportId;
use web_time::Instant;

/// Seconds the tree stays on after the last `ui.*` request: an agent's turn sends them a few
/// seconds apart, and turning it on again costs two passes.
const WARM_S: f64 = 20.0;
/// Seconds between two reads of the desktop's accessibility switch (a screen reader started later).
#[cfg(target_os = "linux")]
const DESKTOP_POLL_S: u64 = 3;

/// The desktop has accessibility on. Until the worker's first answer: on, as stock.
static DESKTOP: AtomicBool = AtomicBool::new(true);

#[derive(Default)]
struct State {
    /// An agent's `ui.*` request turned the tree on and it has not gone cold yet.
    on: bool,
    /// The pass in which it was turned on.
    since_pass: u64,
    /// When a `ui.*` request last came.
    last_use: Option<Instant>,
    /// The desktop worker runs.
    started: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn on_demand() -> bool {
    static ALWAYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::hyprcut::enabled() && !*ALWAYS.get_or_init(|| std::env::var("HYPRCUT_ACCESS_TREE").is_ok_and(|v| v == "always"))
}

/// Whether a control request reads the access tree: every `ui.*` method may (clicks and drags by
/// id, `ui.elements`, `ui.texts`, `ui.state`'s focus, screenshot regions).
fn reads_tree(req: &ControlRequest) -> bool {
    req.method.starts_with("ui.")
}

/// Whether the tree is wanted now: a screen reader, or an agent within [`WARM_S`] of its last
/// `ui.*` request. Going cold clears `on`.
fn wanted(s: &mut State, desktop: bool, now: Instant) -> bool {
    if s.on && s.last_use.is_none_or(|t| now.duration_since(t).as_secs_f64() >= WARM_S) {
        s.on = false;
    }
    desktop || s.on
}

#[cfg(target_os = "linux")]
fn start_desktop_worker() {
    let _ = std::thread::Builder::new().name("hyprcut-a11y".into()).spawn(|| {
        let mut conn = None;
        loop {
            if conn.is_none() {
                conn = zbus::blocking::Connection::session().ok();
            }
            let on = conn.as_ref().and_then(desktop_accessibility);
            if on.is_none() {
                conn = None; // ask again with a new connection next time
            }
            DESKTOP.store(on.unwrap_or(false), Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_secs(DESKTOP_POLL_S));
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn start_desktop_worker() {}

/// `org.a11y.Status.IsEnabled` on the session's accessibility bus; `None` with no session bus or
/// no accessibility service (then AccessKit's adapter stays off too).
#[cfg(target_os = "linux")]
fn desktop_accessibility(conn: &zbus::blocking::Connection) -> Option<bool> {
    let proxy = zbus::blocking::Proxy::new(conn, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status").ok()?;
    proxy.get_property::<bool>("IsEnabled").ok()
}

/// Hook, `app/control.rs` `drain_control`, in place of `keep_access_trees`: true when this module
/// decides, false for stock (always on).
pub fn keep(ctx: &egui::Context) -> bool {
    if !on_demand() {
        return false;
    }
    let start = STATE.with(|s| !std::mem::replace(&mut s.borrow_mut().started, true));
    if start {
        start_desktop_worker();
    }
    settle(ctx);
    true
}

/// Hook, `app/control.rs` `control_after_pass`, after craft's `poll_input` (which turns AccessKit
/// on at the end of every pass): off again unless someone reads the tree.
pub fn after_poll(ctx: &egui::Context) {
    if on_demand() {
        settle(ctx);
        count(STATE.with(|s| s.borrow().on) || DESKTOP.load(Ordering::Relaxed) || crate::hyprcut_dialog_keys::wants_tree(ctx));
    }
}

/// Passes that ended with the tree on and off, and what the first decision was (`perf.stats`).
static BUILT: AtomicU64 = AtomicU64::new(0);
static OFF: AtomicU64 = AtomicU64::new(0);
/// 0 no decision yet, 1 the first was on, 2 the first was off.
static FIRST: AtomicU64 = AtomicU64::new(0);

fn settle(ctx: &egui::Context) {
    let want = STATE.with(|s| wanted(&mut s.borrow_mut(), DESKTOP.load(Ordering::Relaxed), Instant::now())) || crate::hyprcut_dialog_keys::wants_tree(ctx); // an open dialog's buttons
    let _ = FIRST.compare_exchange(0, if want { 1 } else { 2 }, Ordering::Relaxed, Ordering::Relaxed);
    if want { ctx.enable_accesskit() } else { ctx.disable_accesskit() }
}

/// Hook in `after_poll`, once per pass: count where the pass left the tree.
fn count(want_on: bool) {
    (if want_on { &BUILT } else { &OFF }).fetch_add(1, Ordering::Relaxed);
}

/// `perf.stats` part (`hyprcut.accessTree`): whether the gate decides, the desktop's switch, the
/// first decision, and the passes left with the tree on and off. Null with the skin off.
pub fn stats() -> serde_json::Value {
    if !crate::hyprcut::enabled() {
        return serde_json::Value::Null;
    }
    let first = match FIRST.load(Ordering::Relaxed) {
        1 => "on",
        2 => "off",
        _ => "none",
    };
    serde_json::json!({
        "onDemand": on_demand(),
        "desktop": DESKTOP.load(Ordering::Relaxed),
        "first": first,
        "passesOn": BUILT.load(Ordering::Relaxed),
        "passesOff": OFF.load(Ordering::Relaxed),
    })
}

/// Whether a request may run now, as `next_request_if` asks: a `ui.*` request that finds the tree
/// cold turns it on and waits, first in the queue, for a pass that has settled one.
pub fn ready(ctx: &egui::Context, req: &ControlRequest) -> bool {
    if !on_demand() || !reads_tree(req) {
        return true;
    }
    let pass = ctx.cumulative_pass_nr();
    let warm = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.last_use = Some(Instant::now());
        if DESKTOP.load(Ordering::Relaxed) && !s.on {
            // a screen reader's tree is already built; it may still be warming after a switch
            (s.on, s.since_pass) = (true, pass.saturating_sub(2));
        }
        if !s.on {
            (s.on, s.since_pass) = (true, pass);
            return false;
        }
        // the pass that turned it on may have begun without it; the next one builds and settles it
        pass >= s.since_pass + 2
    });
    let host = WindowHost::of(ctx);
    if warm && host.access_tree_view(ViewportId::ROOT).is_some() {
        return true;
    }
    ctx.enable_accesskit();
    host.paint_while_hidden();
    ctx.request_repaint();
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_is_on_for_a_screen_reader_and_for_an_agent_until_it_goes_quiet() {
        let t0 = Instant::now();
        let later = |s: f64| t0 + std::time::Duration::from_secs_f64(s);
        let mut s = State::default();
        // until the worker's first answer the desktop counts as on: a screen reader's first pass
        // has the tree (AGENTS.md rule 21); no test starts the worker
        assert!(wanted(&mut s, DESKTOP.load(Ordering::Relaxed), t0), "the first pass builds the tree");
        assert!(!wanted(&mut s, false, t0), "nobody reads it: off");
        assert!(wanted(&mut s, true, t0), "a screen reader: on");
        s = State { on: true, last_use: Some(t0), ..State::default() };
        assert!(wanted(&mut s, false, later(1.0)), "an agent at work: on");
        assert!(!wanted(&mut s, false, later(WARM_S + 1.0)), "the agent went quiet: off");
        assert!(!s.on, "and its next request warms it again");
        assert!(wanted(&mut s, true, later(WARM_S * 9.0)), "a screen reader keeps it on regardless");
    }
}
