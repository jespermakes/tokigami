//! Tokigami: the add-ons vo cut and rough cut in the open window (Jesper Makes fork, 17 Dec 2026,
//! our design notes on installing workflows, 17 Dec 2026, §2.3, §2.4, §4).
//!
//! The window knows an add-on only by its own `about --json` (`filmcraft_engine::hyprcut_addons`),
//! asked on a worker when Start opens, when an install ends and on `hyprcut.addons.check`; never in
//! a loop. Install, update and "ask the agent to fix it" each open a terminal the user sees, which
//! shows what will happen and waits for Enter; the window never runs an install hidden and never
//! asks for a password. When the install script ends it writes `last-install.json`, and a worker
//! that watches for it asks the add-on again. Every file call and program start here runs on a
//! worker (HYPRCUT.md rule 7); the UI thread only reads what they found.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use filmcraft_engine::hyprcut_addons::{self as addons, Addon, Status};
use filmcraft_engine::hyprcut_workflow::Found;
use serde_json::{Value, json};

use crate::hyprcut_agent::agents;

/// What the workers found and what runs.
#[derive(Default)]
struct Shared {
    /// The last check of each add-on (empty: not asked yet).
    statuses: Vec<Status>,
    /// A check runs now.
    checking: bool,
    /// The add-ons whose install terminal is open, and when it was opened.
    installing: Vec<(&'static str, Instant)>,
    /// A terminal that did not open, or a script that was not written: said once on the status line.
    notice: Option<String>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { statuses: Vec::new(), checking: false, installing: Vec::new(), notice: None });

/// How long an install terminal is watched before the tile gives up waiting for it.
const WATCH_FOR: Duration = Duration::from_secs(2 * 60 * 60);

fn shared<T>(f: impl FnOnce(&mut Shared) -> T) -> Option<T> {
    SHARED.lock().ok().map(|mut s| f(&mut s))
}

/// Asks every add-on again on a worker (`updates`: also whether each is at the reviewed release). One check at a time.
pub fn recheck(ctx: &egui::Context, updates: bool) {
    if shared(|s| std::mem::replace(&mut s.checking, true)) != Some(false) {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-addons-check".into()).spawn(move || {
        let statuses: Vec<Status> = addons::ADDONS.into_iter().map(|a| addons::check(a, updates)).collect();
        shared(|s| {
            s.statuses = statuses;
            s.checking = false;
        });
        ctx.request_repaint();
    });
    if spawned.is_err() {
        shared(|s| s.checking = false);
    }
}

/// Puts what the workers found into `found`: each add-on's health, the installs running and failed.
/// Never reads the drive.
pub fn fill(found: &mut Found) {
    shared(|s| {
        found.installing = s.installing.iter().map(|(k, _)| *k).collect();
        found.failed.clear();
        for st in &s.statuses {
            if let Some(last) = st.last_install.as_ref().filter(|l| !l.ok) {
                found.failed.push((st.key, if last.error.is_empty() { format!("stopped at {}", last.step) } else { last.error.clone() }));
            }
            let slot = if st.key == "vocut" { &mut found.vocut } else { &mut found.roughcut };
            *slot = Some(st.health.clone());
        }
    });
}

/// The message a worker left for the status line, once.
pub fn take_notice() -> Option<String> {
    shared(|s| s.notice.take()).flatten()
}

/// What the last check found, as `hyprcut.addons.check` answers (asks nothing).
pub fn known() -> Value {
    Value::Array(shared(|s| s.statuses.iter().map(Status::to_json).collect()).unwrap_or_default())
}

/// The program the last check found for `key`, as a command line.
pub fn program_of(key: &str) -> Option<String> {
    status_of(key).and_then(|s| s.program).map(|(p, _)| p.line())
}

/// The machine `key` runs on when that is not this one (it is started over ssh), as last found.
pub fn host_of(key: &str) -> Option<String> {
    status_of(key).and_then(|s| s.program).and_then(|(p, _)| p.host().map(str::to_string))
}

fn status_of(key: &str) -> Option<Status> {
    shared(|s| s.statuses.iter().find(|st| st.key == key).cloned()).flatten()
}

/// What a terminal opened for an add-on does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Install,
    Update,
    Fix,
}

/// Hook, `menus::invoke_command`: `hyprcut.addons.check`, `.install`, `.update` and `.fix`.
pub fn command(ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if ![addons::CHECK, addons::INSTALL, addons::UPDATE, addons::FIX, addons::WHERE].contains(&id) || !crate::hyprcut::enabled() {
        return None;
    }
    if id == addons::WHERE {
        return Some(set_where(ctx, params));
    }
    let tool = match addons::tool_param(params) {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    if id == addons::CHECK {
        let updates = params.get("updates").and_then(Value::as_bool).unwrap_or(false);
        recheck(ctx, updates);
        // the answer of the last check: asking runs programs, so the new one comes on a worker
        let list: Vec<Value> =
            shared(|s| s.statuses.iter().filter(|st| tool.is_none_or(|t| t.key == st.key)).map(Status::to_json).collect()).unwrap_or_default();
        return Some(Ok(json!({
            "addons": list,
            "checking": true,
            "note": tl!("A new check runs now; ask again in a few seconds for its answer."),
        })));
    }
    let Some(addon) = tool else { return Some(Err(tl!("tool is needed: vocut or roughcut").to_string())) };
    let job = match id {
        addons::INSTALL => Job::Install,
        addons::UPDATE => Job::Update,
        _ => Job::Fix,
    };
    Some(open(ctx, addon, job))
}

/// `hyprcut.addons.where`: the setting is written and the add-on asked through it on a worker (a
/// file write, and over ssh a network call); the tile follows when the answer is in.
fn set_where(ctx: &egui::Context, params: &Value) -> Result<Value, String> {
    let addon = addons::tool_param(params)?.ok_or_else(|| tl!("tool is needed: vocut or roughcut").to_string())?;
    let command = params.get("command").and_then(Value::as_str).unwrap_or_default().to_string();
    let (params, ctx) = (params.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("hyprcut-addons-where".into())
        .spawn(move || {
            let notice = match addons::set_where(&params) {
                Ok(v) => v.get("state").and_then(Value::as_str).map(|st| format!("{}: {st}", addon.name)),
                Err(e) => Some(e),
            };
            shared(|s| s.notice = notice);
            recheck(&ctx, false);
        })
        .map_err(|e| e.to_string())?;
    Ok(json!({"tool": addon.key, "command": command, "checking": true}))
}

/// Opens the terminal for `job`, after the checks the window can make from what it knows.
fn open(ctx: &egui::Context, addon: &'static Addon, job: Job) -> Result<Value, String> {
    if shared(|s| s.installing.iter().any(|(k, _)| *k == addon.key)) == Some(true) {
        return Err(tlf!("{name} is being installed in a terminal already.", name = addon.name));
    }
    let status = status_of(addon.key);
    if job == Job::Update {
        if status.as_ref().is_some_and(|s| s.busy) {
            return Err(tlf!("A {name} job is running. Update it after the job ends.", name = addon.name));
        }
        if let Some(s) = &status
            && let addons::Health::NeedsUpdate { editor: true, .. } = s.health
        {
            return Err(tlf!("{name} is newer than this Tokigami. Update Tokigami; updating {name} cannot fix that.", name = addon.name));
        }
    }
    if job == Job::Fix && status.as_ref().and_then(|s| s.last_install.as_ref()).is_none_or(|l| l.ok) {
        return Err(tlf!("{name} has no failed install to fix. Install it first.", name = addon.name));
    }
    let dir = addons::addons_dir().ok_or_else(|| tl!("No data folder (HOME is not set).").to_string())?;
    let script = dir.join("install-addon.sh");
    let command = addons::install_command(addon, &script, &dir);
    shared(|s| s.installing.push((addon.key, Instant::now())));
    let ctx = ctx.clone();
    let log = status.and_then(|s| s.last_install).map(|l| l.log).unwrap_or_default();
    let spawned = std::thread::Builder::new().name("hyprcut-addons-terminal".into()).spawn({
        let command = command.clone();
        move || {
            let since = SystemTime::now();
            let opened = write_script(&dir, &script).and_then(|()| launch(addon, job, &dir, &command, &log));
            if let Err(e) = opened {
                shared(|s| {
                    s.installing.retain(|(k, _)| *k != addon.key);
                    s.notice = Some(e);
                });
                ctx.request_repaint();
                return;
            }
            watch(&ctx, addon, &dir, since);
        }
    });
    if spawned.is_err() {
        shared(|s| s.installing.retain(|(k, _)| *k != addon.key));
        return Err(tl!("Could not start the install.").to_string());
    }
    let says = match job {
        Job::Fix => tlf!("A terminal opens with your agent and the error. Tokigami checks {name} again when the install script has run.", name = addon.name),
        _ => tlf!("A terminal opens and shows what it will do; press Enter there to start. Tokigami checks {name} again when it ends.", name = addon.name),
    };
    Ok(json!({"tool": addon.key, "terminal": true, "command": command, "says": says}))
}

/// Writes the install script compiled into this editor where the user can open it. On a worker.
fn write_script(dir: &Path, script: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(script, addons::INSTALL_SCRIPT))
        .map_err(|e| tlf!("The install script was not written to {path}: {e}", path = script.display(), e = e))
}

/// The first coding agent on the PATH, Claude Code first, and how to start it with a first message.
fn fixer() -> Option<(String, bool)> {
    agents::AGENTS.iter().map(|a| a.program_now()).find(|p| agents::on_path(p)).map(|p| {
        // claude and codex take the first message as an argument; another agent gets it printed
        let takes_prompt = p.ends_with("claude") || p.ends_with("codex");
        (p, takes_prompt)
    })
}

/// What the agent is asked after a failed install (§2.4).
fn fix_request(addon: &Addon, command: &str, log: &str) -> String {
    format!(
        "The install of Tokigami's {name} add-on failed on this machine. The install command is: {command}. The log of the failed run is {log}. \
         Make this install work on this machine. Explain each command before you run it. Ask me before anything needs sudo. \
         Change nothing outside this folder and the package manager. When it works, run the install command again: Tokigami trusts only \
         its own check, `{key} about --json`.",
        name = addon.name,
        key = addon.key,
        log = if log.is_empty() { "not kept" } else { log },
    )
}

/// What the terminal says before an update runs: the release it goes to, which is the one the
/// script installs.
fn update_says(addon: &Addon) -> String {
    match addons::reviewed_tag(addon.key) {
        Some(tag) => tlf!(
            "Updating {name} to {tag}, the release this Tokigami was checked with. The version you have stays until that one passes its own check.",
            name = addon.name,
            tag = tag
        ),
        None => tlf!("This Tokigami names no release of {name} to update to; the script says so and changes nothing.", name = addon.name),
    }
}

/// Opens the terminal: the install script after Enter, or the agent in the add-on's folder. On a worker.
fn launch(addon: &Addon, job: Job, dir: &Path, command: &str, log: &str) -> Result<(), String> {
    let (what, run) = match job {
        Job::Install => (format!("{}\n\n  {}", tlf!("Installing {name} for Tokigami.", name = addon.name), crate::i18n::t(addon.what)), command.to_string()),
        Job::Update => (update_says(addon), command.to_string()),
        Job::Fix => {
            let (agent, takes_prompt) =
                fixer().ok_or_else(|| tl!("No coding agent found to fix the install. Install Claude Code or Codex first.").to_string())?;
            let home = dir.join(addon.key);
            std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
            let ask = fix_request(addon, command, log);
            let start = if takes_prompt {
                format!("{} {}", agents::sh_quote(&agent), agents::sh_quote(&ask))
            } else {
                format!("printf '%s\\n\\n' {}; {}", agents::sh_quote(&ask), agents::sh_quote(&agent))
            };
            (
                tlf!("Asking your agent to fix the {name} install. It asks you before anything needs sudo.", name = addon.name),
                format!("cd {} && {start}", agents::sh_quote(&home.to_string_lossy())),
            )
        }
    };
    let script = agents::confirm_script(&what, &run);
    let (program, args) = agents::terminal(&script).ok_or_else(|| tlf!("No terminal found. Run this yourself: {command}", command = run))?;
    let mut child = Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| tlf!("Could not open a terminal ({program}): {e}", program = program, e = e))?;
    let _ = std::thread::Builder::new().name("hyprcut-addons-reap".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Waits for the install script to write `last-install.json` after `since` (a terminal launcher
/// may return at once, so its exit says nothing), then asks the add-on again. Gives up after
/// [`WATCH_FOR`], or when the user asked to check again meanwhile. On a worker.
fn watch(ctx: &egui::Context, addon: &'static Addon, dir: &Path, since: SystemTime) {
    let file: PathBuf = dir.join(addon.key).join("last-install.json");
    let started = Instant::now();
    while started.elapsed() < WATCH_FOR {
        if shared(|s| s.installing.iter().any(|(k, _)| *k == addon.key)) != Some(true) {
            return; // "check again" ended the wait
        }
        if std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t >= since) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    shared(|s| s.installing.retain(|(k, _)| *k != addon.key));
    recheck(ctx, false);
    ctx.request_repaint();
}

/// "check again" on an installing tile: stop waiting for the terminal and ask the add-on now.
pub fn stop_waiting(ctx: &egui::Context, key: &str) {
    shared(|s| s.installing.retain(|(k, _)| *k != key));
    recheck(ctx, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_names_the_release_it_installs() {
        for addon in addons::ADDONS {
            let says = update_says(addon);
            assert!(says.contains(addons::reviewed_tag(addon.key).unwrap()) && !says.contains("newest"), "{says}");
        }
    }

    #[test]
    fn the_agent_is_told_the_rules_and_where_the_error_is() {
        let ask = fix_request(&addons::VOCUT, "bash '/x/install-addon.sh' vocut ...", "/x/vocut/install.log");
        for must in ["/x/vocut/install.log", "sudo", "Change nothing outside", "about --json", "install-addon.sh"] {
            assert!(ask.contains(must), "{must}");
        }
    }
}
