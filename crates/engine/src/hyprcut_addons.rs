//! Tokigami: the add-ons vo cut and rough cut, and the one question the editor asks them
//! (Jesper Makes fork, 17 Dec 2026; `docs/hyprcut/workflow-install-2026-12-17.md` §2 to §4).
//!
//! An add-on is a program outside the editor, in its own public repo. The editor finds it (the
//! `TOKIGAMI_<TOOL>_CMD` override, else the command the user set with [`WHERE`], else the release
//! the install script made current in `<data>/hyprcut/addons/<tool>/current`, else the PATH), runs
//! `<tool> about --json` with a
//! [`TIMEOUT`], and goes only by that answer: its version, its contract number, what it misses and
//! how to fix that, how to start a job. A contract number the editor does not speak is never a
//! guess: the add-on "needs update" (or the editor does, when the add-on is newer).
//!
//! Installing is a plain script ([`INSTALL_SCRIPT`]) that the window runs in a terminal the user
//! sees; headless, `hyprcut.addons.install` only says how. Nothing here touches the drive or starts
//! a program on the calling thread's behalf when that is the UI thread: [`check`] and [`latest_tag`]
//! are for workers (HYPRCUT.md rule 7).
//!
//! An update goes to the release pinned in the script ([`reviewed_tag`]), never to whatever tag is
//! newest: that one nobody has reviewed for this editor.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use web_time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad};
use crate::{Result, Session};

/// The contract numbers this editor speaks (`about --json`'s `contract`).
pub const CONTRACTS: [u64; 1] = [1];
/// How long `about --json` may take before the add-on counts as not answering.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// The most of an answer read (a real one is a few hundred bytes).
const MAX_ANSWER: u64 = 1 << 20;

/// The install script, compiled in so it always matches this editor's contract. The window writes
/// it to `<addons>/install-addon.sh` and runs it in a terminal: `bash install-addon.sh TOOL REPO ADDONS`.
pub const INSTALL_SCRIPT: &str = include_str!("../../../tools/addons/install-addon.sh");

/// Check the add-ons again (`{"tool":?}`), and with `{"updates":true}` say which of them are not at
/// the release this editor was reviewed with. Asks no server.
pub const CHECK: &str = "hyprcut.addons.check";
/// Install an add-on: a terminal the user sees runs the install script.
pub const INSTALL: &str = "hyprcut.addons.install";
/// Bring an installed add-on to the release this editor was reviewed with, between jobs: the same script.
pub const UPDATE: &str = "hyprcut.addons.update";
/// After a failed install: the user's agent, in a terminal, with the script and the log.
pub const FIX: &str = "hyprcut.addons.fix";
/// Where an add-on runs: `{"tool", "command"}` sets the command that starts it (`ssh studio vocut`
/// for one on another machine), kept in `<addons>/<tool>/command`; no command goes back to this
/// machine's own install.
pub const WHERE: &str = "hyprcut.addons.where";

/// One add-on.
#[derive(Debug, PartialEq, Eq)]
pub struct Addon {
    /// The program, the folder and the `about` answer's `tool`.
    pub key: &'static str,
    /// The name a person reads.
    pub name: &'static str,
    /// The environment variable that may name the program instead (a lab stub, a dev checkout).
    pub cmd_env: &'static str,
    /// The environment variable that may name another repo to install from (the lab's local one).
    pub repo_env: &'static str,
    /// Where its releases come from.
    pub repo: &'static str,
    /// What the install does, said before anything runs (§2.4, step 1).
    pub what: &'static str,
}

pub const VOCUT: Addon = Addon {
    key: "vocut",
    name: "VO cut",
    cmd_env: "TOKIGAMI_VOCUT_CMD",
    repo_env: "TOKIGAMI_VOCUT_REPO",
    repo: "https://github.com/jespermakes/tokigami-vocut",
    what: "About 2 GB. Downloads the vocut release this Tokigami was checked with, from github.com/jespermakes/tokigami-vocut, and its speech models from Hugging Face. Needs ffmpeg, uv and git; asks for your password only to install those with pacman.",
};

pub const ROUGHCUT: Addon = Addon {
    key: "roughcut",
    name: "rough cut",
    cmd_env: "TOKIGAMI_ROUGHCUT_CMD",
    repo_env: "TOKIGAMI_ROUGHCUT_REPO",
    repo: "https://github.com/jespermakes/tokigami-roughcut",
    what: "A few hundred MB beside vo cut, which it needs first. Downloads the roughcut release this Tokigami was checked with, from github.com/jespermakes/tokigami-roughcut. The picture choices are made by Claude Code, on your own plan.",
};

pub const ADDONS: [&Addon; 2] = [&VOCUT, &ROUGHCUT];

/// The add-on with this key.
pub fn find(key: &str) -> Option<&'static Addon> {
    ADDONS.into_iter().find(|a| a.key == key)
}

impl Addon {
    /// The repo to install from: the override, else its own.
    pub fn repo_now(&self) -> String {
        std::env::var(self.repo_env).ok().filter(|r| !r.is_empty()).unwrap_or_else(|| self.repo.to_string())
    }
}

// ------------------------------------------------------------------------------- the answer

/// What an add-on says about itself (`about --json`, contract 1).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct About {
    pub tool: String,
    pub version: String,
    #[serde(default)]
    pub commit: String,
    pub contract: u64,
    pub ready: bool,
    #[serde(default)]
    pub missing: Vec<Missing>,
    #[serde(default)]
    pub needs: Needs,
    #[serde(default)]
    pub jobs: BTreeMap<String, Job>,
    #[serde(default)]
    pub credits: Vec<String>,
}

/// One thing the add-on misses, in its own words, with the command that fixes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Missing {
    pub what: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub fix: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Needs {
    #[serde(default)]
    pub ffmpeg: bool,
    #[serde(default)]
    pub agent: bool,
}

/// How to start one job: the arguments after the program (with `{name}` holes), and where its
/// progress and result appear.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Job {
    pub argv: Vec<String>,
    #[serde(default)]
    pub progress: Option<String>,
    #[serde(default)]
    pub result: Option<String>,
}

impl Job {
    /// The arguments with the holes filled; a hole with no value is an error, never left in.
    pub fn args(&self, values: &BTreeMap<&str, String>) -> std::result::Result<Vec<String>, String> {
        self.argv.iter().map(|a| fill(a, values)).collect()
    }
}

fn fill(text: &str, values: &BTreeMap<&str, String>) -> std::result::Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else { return Err(format!("an unclosed hole in {text}")) };
        let name = &rest[open + 1..open + close];
        out.push_str(values.get(name).ok_or_else(|| format!("no value for {{{name}}}"))?);
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// How an add-on stands, from its answer alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    /// No program found.
    NotInstalled,
    /// It did not start, crashed, or gave no answer in [`TIMEOUT`]: what happened.
    NotAnswering(String),
    /// It answered, but not with an `about` this editor can read: what was wrong.
    Broken(String),
    /// It speaks a contract this editor does not. `editor`: the add-on is newer than the editor,
    /// so it is Tokigami that needs the update.
    NeedsUpdate {
        contract: u64,
        version: String,
        editor: bool,
    },
    /// It works once what it misses is there (never empty: an add-on that says not ready and names
    /// nothing gets a line of its own).
    Missing(About),
    Ready(About),
}

impl Health {
    /// The state word a tile shows (never a colour alone).
    pub fn word(&self) -> &'static str {
        match self {
            Health::NotInstalled => "not installed",
            Health::NotAnswering(_) => "not answering",
            Health::Broken(_) => "broken install",
            Health::NeedsUpdate { editor: false, .. } => "needs update",
            Health::NeedsUpdate { editor: true, .. } => "needs a newer Tokigami",
            Health::Missing(_) => "missing a part",
            Health::Ready(_) => "ready",
        }
    }

    pub fn about(&self) -> Option<&About> {
        match self {
            Health::Missing(a) | Health::Ready(a) => Some(a),
            _ => None,
        }
    }

    /// One plain line on what is wrong and how to fix it; empty when it is ready or not installed.
    pub fn detail(&self) -> String {
        match self {
            Health::NotInstalled | Health::Ready(_) => String::new(),
            Health::NotAnswering(why) | Health::Broken(why) => why.clone(),
            Health::NeedsUpdate { contract, version, editor: false } => {
                format!("{version} speaks contract {contract}, which this Tokigami does not know: update it")
            }
            Health::NeedsUpdate { contract, version, editor: true } => {
                format!("{version} speaks contract {contract}, newer than this Tokigami knows: update Tokigami")
            }
            Health::Missing(a) => a
                .missing
                .iter()
                .map(|m| if m.fix.is_empty() { format!("needs {}", m.what) } else { format!("needs {}: {}", m.what, m.fix) })
                .collect::<Vec<_>>()
                .join("; "),
        }
    }
}

/// Reads one answer of `tool`'s `about --json`. Only this decides how it stands.
pub fn read_about(tool: &str, stdout: &str) -> Health {
    let v: Value = match serde_json::from_str(stdout.trim()) {
        Ok(v) => v,
        Err(e) => return Health::Broken(format!("about --json gave no JSON ({e})")),
    };
    let Some(contract) = v.get("contract").and_then(Value::as_u64) else {
        return Health::Broken("about --json names no contract number".into());
    };
    let version = v.get("version").and_then(Value::as_str).unwrap_or("this version").to_string();
    // checked before the rest: a contract we do not speak may have another shape
    if !CONTRACTS.contains(&contract) {
        let editor = CONTRACTS.iter().all(|c| contract > *c);
        return Health::NeedsUpdate { contract, version, editor };
    }
    let mut about: About = match serde_json::from_value(v) {
        Ok(a) => a,
        Err(e) => return Health::Broken(format!("about --json does not keep contract {contract}: {e}")),
    };
    if about.tool != tool {
        return Health::Broken(format!("the program answers as {:?}, not {tool}", about.tool));
    }
    if about.ready {
        return Health::Ready(about);
    }
    if about.missing.is_empty() {
        about.missing.push(Missing { what: "a part it does not name".into(), why: "it says it is not ready".into(), fix: "install again".into() });
    }
    Health::Missing(about)
}

// ------------------------------------------------------------------------------ finding it

/// How to start an add-on: its program and any words before the add-on's own arguments. With
/// `ssh` in front (`ssh studio vocut`), the add-on runs on the machine called studio: the handshake
/// and every job go through the same words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program(pub Vec<String>);

impl Program {
    /// One path, as a program found on this machine.
    pub fn path(p: &Path) -> Program {
        Program(vec![p.to_string_lossy().into_owned()])
    }

    /// The words of a command line, split at spaces (no quoting: a path with a space goes in a
    /// small script instead). None when it is empty.
    pub fn parse(line: &str) -> Option<Program> {
        let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        (!words.is_empty()).then_some(Program(words))
    }

    /// The command line, as a person would type it.
    pub fn line(&self) -> String {
        self.0.join(" ")
    }

    /// The machine it runs on, when it is started over ssh: the first word after `ssh` that is not
    /// an option. None: this machine.
    pub fn host(&self) -> Option<&str> {
        let (first, rest) = self.0.split_first()?;
        if Path::new(first).file_name() != Some(OsStr::new("ssh")) {
            return None;
        }
        rest.iter().find(|w| !w.starts_with('-')).map(String::as_str)
    }

    /// The process for `args` after these words. Over ssh it never asks for a password: the
    /// window has no terminal to ask in, so a missing key fails at once and says so.
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.0[0]);
        if self.host().is_some() {
            c.args(["-o", "BatchMode=yes"]);
        }
        c.args(&self.0[1..]).args(args);
        c
    }
}

/// The file that keeps where `tool` runs ([`WHERE`]).
pub fn command_file(addons: &Path, tool: &str) -> PathBuf {
    addons.join(tool).join("command")
}

/// Keeps `command` as where `tool` runs, or forgets it (`None` or empty: this machine's own
/// install). Writes the drive: on a worker or headless.
pub fn set_command(addons: &Path, tool: &str, command: Option<&str>) -> std::io::Result<()> {
    let file = command_file(addons, tool);
    match command.and_then(Program::parse) {
        Some(p) => {
            if let Some(d) = file.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(file, format!("{}\n", p.line()))
        }
        None if file.exists() => std::fs::remove_file(file),
        None => Ok(()),
    }
}

/// Where the program was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The `TOKIGAMI_<TOOL>_CMD` override.
    Env,
    /// The command the user set with [`WHERE`].
    Setting,
    /// In the add-ons folder: the release the install script made current, else the agent's checkout.
    Installed,
    Path,
}

/// Where the editor installs add-ons: `<data>/tokigami/addons` (the install plan, §2.2).
pub fn addons_dir() -> Option<PathBuf> {
    crate::hyprcut_data::data().map(|d| d.join("addons"))
}

/// The program of `addon`: `env` (its override's value), else the command set with [`WHERE`],
/// else its current release in `addons` (or the agent's checkout there), else on `path`. An override or setting that names
/// nothing found is still returned, so running it says so instead of quietly falling back. Reads
/// the drive: never on the UI thread.
pub fn locate(addon: &Addon, env: Option<OsString>, addons: Option<&Path>, path: Option<&OsStr>) -> Option<(Program, Source)> {
    let in_path = |name: &OsStr| path.and_then(|p| std::env::split_paths(p).map(|d| d.join(name)).find(|f| f.is_file()));
    // a lone program name is looked up on the PATH; more words (ssh host tool) run as given
    let resolve = |mut p: Program| {
        if p.0.len() == 1
            && Path::new(&p.0[0]).components().count() == 1
            && let Some(found) = in_path(OsStr::new(&p.0[0]))
        {
            p.0[0] = found.to_string_lossy().into_owned();
        }
        p
    };
    if let Some(cmd) = env.and_then(|v| Program::parse(&v.to_string_lossy())) {
        return Some((resolve(cmd), Source::Env));
    }
    let set = addons.and_then(|a| std::fs::read_to_string(command_file(a, addon.key)).ok()).and_then(|t| Program::parse(&t));
    if let Some(cmd) = set {
        return Some((resolve(cmd), Source::Setting));
    }
    // the install script's current release, else the checkout the card's set-up prompt has the
    // user's agent make (`addons/<tool>/repo`, hyprcut_workflow.rs)
    let installed = addons.and_then(|a| ["current", "repo"].into_iter().map(|d| a.join(addon.key).join(d).join("bin").join(addon.key)).find(|f| f.is_file()));
    if let Some(p) = installed {
        return Some((Program::path(&p), Source::Installed));
    }
    in_path(OsStr::new(addon.key)).map(|p| (Program::path(&p), Source::Path))
}

/// Runs `program about --json`, waiting at most `timeout`, and reads the answer. Starts a program:
/// never on the UI thread.
pub fn ask(tool: &str, program: &Path, timeout: Duration) -> Health {
    ask_program(tool, &Program::path(program), timeout)
}

/// [`ask`], for a program that may be more than one word (`ssh studio vocut`).
pub fn ask_program(tool: &str, program: &Program, timeout: Duration) -> Health {
    let mut child = match program.command(&["about", "--json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return Health::NotAnswering(format!("{} did not start: {e}", program.line())),
    };
    // readers on their own threads: a program that leaves a child holding the pipe never blocks us
    let pipe = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(r) = r {
            let _ = std::thread::Builder::new().name("hyprcut-addon-read".into()).spawn(move || {
                let mut buf = String::new();
                let _ = r.take(MAX_ANSWER).read_to_string(&mut buf);
                let _ = tx.send(buf);
            });
        }
        rx
    };
    let out = pipe(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = pipe(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(15)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Health::NotAnswering(format!("no answer in {} s", timeout.as_secs()));
            }
            Err(e) => return Health::NotAnswering(e.to_string()),
        }
    };
    let left = timeout.saturating_sub(start.elapsed()).max(Duration::from_millis(200));
    let stdout = out.recv_timeout(left).unwrap_or_default();
    let health = read_about(tool, &stdout);
    // a tool may exit 1 when not ready and still answer: the answer counts. No answer and a failure: say how it failed
    if matches!(health, Health::Broken(_)) && !status.success() {
        let stderr = err.recv_timeout(Duration::from_millis(200)).unwrap_or_default();
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        let code = status.code().map_or_else(|| "a signal".to_string(), |c| format!("code {c}"));
        return Health::NotAnswering(if last.is_empty() { format!("about --json failed ({code})") } else { format!("about --json failed ({code}): {last}") });
    }
    health
}

// --------------------------------------------------------------------- installs and updates

/// What the install script wrote when it ended (`<addons>/<tool>/last-install.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LastInstall {
    pub ok: bool,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub step: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub log: String,
    #[serde(default)]
    pub at: String,
}

/// What the install script wrote when a release became current (`<addons>/<tool>/installed.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Installed {
    pub tag: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub selftest: String,
}

/// The file a running job of `tool` holds (its pid on the first line); the install script will not
/// switch releases while it is there and that pid lives.
pub fn busy_file(addons: &Path, tool: &str) -> PathBuf {
    addons.join(tool).join("busy")
}

/// Marks a job of `tool` as running until dropped (§4.1). Writes the drive: on a worker.
pub struct Busy(PathBuf);

impl Busy {
    pub fn start(addons: &Path, tool: &str) -> std::io::Result<Busy> {
        let f = busy_file(addons, tool);
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&f, format!("{}\n", std::process::id()))?;
        Ok(Busy(f))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether a job of `tool` runs now (the busy file names a live process). Reads the drive.
pub fn is_busy(addons: &Path, tool: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(busy_file(addons, tool)) else { return false };
    let Some(pid) = text.lines().next().and_then(|l| l.trim().parse::<u32>().ok()) else { return false };
    // /proc says whether it lives; where there is none, trust the file
    let proc = Path::new("/proc");
    !proc.is_dir() || proc.join(pid.to_string()).exists()
}

/// The newest release tag at `repo` (`git ls-remote --tags`, a few hundred bytes), or why not.
/// Network: only on a click, on a worker.
pub fn latest_tag(repo: &str, timeout: Duration) -> std::result::Result<String, String> {
    let mut child = Command::new("git")
        .args(["ls-remote", "--tags", "--refs", "--sort=-version:refname", repo])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("git did not start: {e}"))?;
    let mut stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("hyprcut-addon-tags".into()).spawn(move || {
        let mut buf = String::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.take(MAX_ANSWER).read_to_string(&mut buf);
        }
        let _ = tx.send(buf);
    });
    let Ok(text) = rx.recv_timeout(timeout) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("no answer from {repo} in {} s", timeout.as_secs()));
    };
    let ok = child.wait().is_ok_and(|s| s.success());
    newest_tag(&text).filter(|_| ok).ok_or_else(|| format!("no release found at {repo}"))
}

/// The first tag of `git ls-remote --tags --refs --sort=-version:refname` output.
pub fn newest_tag(ls_remote: &str) -> Option<String> {
    ls_remote.lines().find_map(|l| l.split_once("refs/tags/").map(|(_, t)| t.trim().to_string())).filter(|t| !t.is_empty())
}

/// The release of `tool` that [`INSTALL_SCRIPT`] installs: the tag in its `PINS` table. Read from
/// the script itself, so what an update promises and what it installs cannot drift apart.
pub fn reviewed_tag(tool: &str) -> Option<&'static str> {
    let table = INSTALL_SCRIPT.split_once("\nPINS='")?.1.split_once('\'')?.0;
    table.lines().map(str::split_whitespace).find_map(|mut words| if words.next() == Some(tool) { words.next() } else { None })
}

/// The release an update of `tool` would bring: the reviewed one, when another is installed.
fn update_for(tool: &str, installed: Option<&Installed>) -> Option<String> {
    let reviewed = reviewed_tag(tool)?;
    installed.filter(|i| i.tag != reviewed).map(|_| reviewed.to_string())
}

// ---------------------------------------------------------------------------- rough cut pin

/// The roughcut release a film room was made with (`film-room.json`'s `"roughcut": {"release":...}`).
/// None: the film room names none (made before pinning, or not yet started). Reads the drive.
pub fn pinned_release(film_room: &Path) -> Option<String> {
    let text = std::fs::read_to_string(film_room.join("film-room.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.pointer("/roughcut/release").and_then(Value::as_str).map(str::to_string).filter(|t| !t.is_empty())
}

/// The roughcut program for a film room (§4.2): the release it is pinned to, which stays on disk
/// while a film names it; unpinned, the current one. An error when the pinned release is gone, so
/// the page asks to move the film instead of running another version on it. Reads the drive.
pub fn roughcut_for(addons: &Path, film_room: &Path) -> std::result::Result<PathBuf, String> {
    let current = addons.join("roughcut").join("current").join("bin").join("roughcut");
    let Some(tag) = pinned_release(film_room) else {
        return if current.is_file() { Ok(current) } else { Err("rough cut is not installed".into()) };
    };
    if tag.contains('/') || tag.starts_with('.') {
        return Err(format!("film-room.json names an odd release: {tag}"));
    }
    let pinned = addons.join("roughcut").join("releases").join(&tag).join("bin").join("roughcut");
    if pinned.is_file() { Ok(pinned) } else { Err(format!("this film uses roughcut {tag}, which is no longer installed")) }
}

/// Pins a film room to `tag` (writes `film-room.json`, keeping what else is in it). Writes the drive.
pub fn pin_release(film_room: &Path, tag: &str) -> std::io::Result<()> {
    let file = film_room.join("film-room.json");
    let mut v: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
    if !v.is_object() {
        v = json!({});
    }
    v["roughcut"] = json!({"release": tag});
    std::fs::write(file, serde_json::to_string_pretty(&v).unwrap_or_default())
}

// ------------------------------------------------------------------------------ the check

/// One add-on as the check found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub key: &'static str,
    pub health: Health,
    pub program: Option<(Program, Source)>,
    pub installed: Option<Installed>,
    pub last_install: Option<LastInstall>,
    pub busy: bool,
    /// The release this editor was reviewed with, when another one is installed and the check was
    /// asked for it (`{"updates":true}`).
    pub update: Option<String>,
}

impl Status {
    pub fn to_json(&self) -> Value {
        let a = self.health.about();
        json!({
            "tool": self.key,
            "state": self.health.word(),
            "detail": self.health.detail(),
            "version": a.map(|a| a.version.clone()),
            "commit": a.map(|a| a.commit.clone()),
            "contract": a.map(|a| a.contract),
            "missing": a.map(|a| a.missing.clone()).unwrap_or_default(),
            "jobs": a.map(|a| a.jobs.clone()).unwrap_or_default(),
            "credits": a.map(|a| a.credits.clone()).unwrap_or_default(),
            "program": self.program.as_ref().map(|(p, _)| p.line()),
            "source": self.program.as_ref().map(|(_, s)| *s),
            "host": self.program.as_ref().and_then(|(p, _)| p.host()),
            "installed": self.installed,
            "lastInstall": self.last_install,
            "busy": self.busy,
            "update": self.update,
        })
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(file: &Path) -> Option<T> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// Finds and asks one add-on. Reads the drive and starts programs: never on the UI thread.
pub fn check(addon: &'static Addon, updates: bool) -> Status {
    let addons = addons_dir();
    let path = std::env::var_os("PATH");
    let program = locate(addon, std::env::var_os(addon.cmd_env), addons.as_deref(), path.as_deref());
    let health = program.as_ref().map_or(Health::NotInstalled, |(p, _)| ask_program(addon.key, p, TIMEOUT));
    let home = addons.as_ref().map(|a| a.join(addon.key));
    let installed: Option<Installed> = home.as_ref().and_then(|h| read_json(&h.join("installed.json")));
    let update = if updates { update_for(addon.key, installed.as_ref()) } else { None };
    Status {
        key: addon.key,
        health,
        program,
        last_install: home.as_ref().and_then(|h| read_json(&h.join("last-install.json"))),
        installed,
        busy: addons.as_deref().is_some_and(|a| is_busy(a, addon.key)),
        update,
    }
}

/// The command that installs `addon` from the script at `script`, as the terminal runs it.
pub fn install_command(addon: &Addon, script: &Path, addons: &Path) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    format!("bash {} {} {} {}", q(&script.to_string_lossy()), addon.key, q(&addon.repo_now()), q(&addons.to_string_lossy()))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec =
        |id, label, params, run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: false, named: NamedKeys::NONE };
    vec![
        spec(
            CHECK,
            "Check Add-ons",
            r#"{"tool":"vocut"|"roughcut"?, "updates":bool?}  (runs each add-on's about --json; updates: also names the release this Tokigami was checked with, when another is installed)"#,
            check_headless,
        ),
        spec(
            INSTALL,
            "Install Add-on",
            r#"{"tool":"vocut"|"roughcut"}  (a terminal the user sees runs the install script; then the editor checks again)"#,
            install_headless,
        ),
        spec(
            UPDATE,
            "Update Add-on",
            r#"{"tool":"vocut"|"roughcut"}  (to the release this Tokigami was checked with, never while one of its jobs runs)"#,
            update_headless,
        ),
        spec(
            FIX,
            "Fix Add-on Install With the Agent",
            r#"{"tool":"vocut"|"roughcut"}  (after a failed install: the agent in a terminal, with the script and the log)"#,
            fix_headless,
        ),
        spec(
            WHERE,
            "Where an Add-on Runs",
            r#"{"tool":"vocut"|"roughcut", "command":str?}  (the command that starts it, e.g. "ssh studio vocut" for one on another machine; left out: this machine's own install)"#,
            where_headless,
        ),
    ]
}

/// [`WHERE`]: keeps or forgets the command, then checks the add-on through it. Writes the drive and
/// starts a program: on a worker or headless.
pub fn set_where(params: &Value) -> std::result::Result<Value, String> {
    let addon = tool_param(params)?.ok_or("tool is needed: vocut or roughcut")?;
    let command = match params.get("command") {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) => Some(c.as_str()),
        Some(_) => return Err("command must be words, like \"ssh studio vocut\"".into()),
    };
    let addons = addons_dir().ok_or("no data folder (HOME is not set)")?;
    set_command(&addons, addon.key, command).map_err(|e| format!("could not keep the command: {e}"))?;
    Ok(check(addon, false).to_json())
}

fn where_headless(_: &mut Session, params: &Value) -> Result<Value> {
    set_where(params).map_err(|e| bad(WHERE, e))
}

/// Parses the `tool` parameter.
pub fn tool_param(params: &Value) -> std::result::Result<Option<&'static Addon>, String> {
    match params.get("tool") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(k)) => find(k).map(Some).ok_or_else(|| format!("no add-on called {k}: vocut or roughcut")),
        Some(_) => Err("tool must be vocut or roughcut".into()),
    }
}

/// Every add-on, or the one `params` names, checked. Starts programs: on a worker or headless.
pub fn check_all(params: &Value) -> std::result::Result<Value, String> {
    let one = tool_param(params)?;
    let updates = params.get("updates").and_then(Value::as_bool).unwrap_or(false);
    let list: Vec<Value> = ADDONS.into_iter().filter(|a| one.is_none_or(|o| o == *a)).map(|a| check(a, updates).to_json()).collect();
    Ok(json!({"addons": list}))
}

fn check_headless(_: &mut Session, params: &Value) -> Result<Value> {
    check_all(params).map_err(|e| bad(CHECK, e))
}

/// Headless there is no terminal the user sees: say what to run instead of running it hidden.
fn terminal_only(cmd: &str, params: &Value) -> Result<Value> {
    let addon = tool_param(params).map_err(|e| bad(cmd, e))?.ok_or_else(|| bad(cmd, "tool is needed: vocut or roughcut"))?;
    let addons = addons_dir().ok_or_else(|| bad(cmd, "no data folder (HOME is not set)"))?;
    let command = install_command(addon, &addons.join("install-addon.sh"), &addons);
    Err(bad(cmd, format!("an install runs only in a terminal the user sees, from the open window; none here. The window runs: {command}")))
}

fn install_headless(_: &mut Session, params: &Value) -> Result<Value> {
    terminal_only(INSTALL, params)
}

fn update_headless(_: &mut Session, params: &Value) -> Result<Value> {
    terminal_only(UPDATE, params)
}

fn fix_headless(_: &mut Session, params: &Value) -> Result<Value> {
    terminal_only(FIX, params)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(contract: u64, ready: bool, missing: &str) -> String {
        format!(
            r#"{{"tool":"vocut","version":"0.2.0","commit":"9022808","contract":{contract},"ready":{ready},"missing":[{missing}],
               "needs":{{"ffmpeg":true,"agent":false}},
               "jobs":{{"cut":{{"argv":["run","--script","{{script}}","--out","{{out}}"],"result":"{{out}}/vo.xml"}}}},
               "credits":["Parakeet TDT 0.6B v3, CC-BY-4.0, NVIDIA"]}}"#
        )
    }

    #[test]
    fn only_a_contract_we_speak_is_read_and_another_says_who_needs_the_update() {
        assert!(matches!(read_about("vocut", &answer(1, true, "")), Health::Ready(_)));
        // a newer add-on: the editor needs the update, whatever else it says
        let newer = read_about("vocut", r#"{"tool":"vocut","version":"9.0.0","contract":7,"whatever":"shape"}"#);
        assert!(matches!(newer, Health::NeedsUpdate { editor: true, .. }), "{newer:?}");
        let older = read_about("vocut", &answer(0, true, ""));
        assert!(matches!(older, Health::NeedsUpdate { editor: false, .. }), "{older:?}");
        assert_ne!(newer.word(), "ready");
        assert_ne!(older.word(), newer.word(), "the two say which side to update");
    }

    #[test]
    fn what_is_missing_is_named_with_its_fix_and_never_a_bare_not_ready() {
        let h = read_about("vocut", &answer(1, false, r#"{"what":"models","why":"not found","fix":"bin/setup --models-only"}"#));
        assert!(matches!(h, Health::Missing(_)));
        assert!(h.detail().contains("models") && h.detail().contains("bin/setup --models-only"), "{}", h.detail());
        let nameless = read_about("vocut", &answer(1, false, ""));
        assert!(!nameless.detail().is_empty(), "not ready and nothing named still says something");
    }

    #[test]
    fn an_answer_that_is_not_ours_is_a_broken_install() {
        for bad in ["", "vocut 0.2.0", r#"{"tool":"vocut"}"#, r#"{"tool":"vocut","contract":1}"#, &answer(1, true, "").replace("\"vocut\"", "\"other\"")] {
            assert!(matches!(read_about("vocut", bad), Health::Broken(_)), "{bad}");
        }
    }

    #[test]
    fn a_job_fills_every_hole_or_refuses() {
        let Health::Ready(a) = read_about("vocut", &answer(1, true, "")) else { panic!() };
        let job = &a.jobs["cut"];
        let mut v = BTreeMap::new();
        v.insert("script", "/f/s.md".to_string());
        assert!(job.args(&v).is_err(), "a hole left empty");
        v.insert("out", "/f/out".to_string());
        assert_eq!(job.args(&v).unwrap(), ["run", "--script", "/f/s.md", "--out", "/f/out"]);
    }

    fn p_host(words: &[&str]) -> Option<String> {
        Program(words.iter().map(|w| w.to_string()).collect()).host().map(str::to_string)
    }

    /// A stub add-on: a shell script on a temp PATH.
    #[cfg(unix)]
    fn stub(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = dir.join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }

    #[test]
    #[cfg(unix)]
    fn asking_a_stub_reads_its_answer_and_gives_up_on_one_that_hangs() {
        let dir = tempfile::tempdir().unwrap();
        let json = answer(1, true, "").replace('\n', " ");
        let good = stub(dir.path(), "good", &format!("[ \"$1 $2\" = 'about --json' ] || exit 2\ncat <<'EOF'\n{json}\nEOF"));
        assert!(matches!(ask("vocut", &good, TIMEOUT), Health::Ready(_)));
        // not ready may exit 1 and still answer
        let not_ready = stub(dir.path(), "not-ready", &format!("cat <<'EOF'\n{}\nEOF\nexit 1", answer(1, false, "").replace('\n', " ")));
        assert!(matches!(ask("vocut", &not_ready, TIMEOUT), Health::Missing(_)));
        let crash = stub(dir.path(), "crash", "echo 'Traceback: no module vocut' >&2; exit 1");
        let h = ask("vocut", &crash, TIMEOUT);
        assert!(matches!(&h, Health::NotAnswering(w) if w.contains("no module vocut")), "{h:?}");
        let hang = stub(dir.path(), "hang", "sleep 30");
        let started = Instant::now();
        assert!(matches!(ask("vocut", &hang, Duration::from_millis(300)), Health::NotAnswering(_)));
        assert!(started.elapsed() < Duration::from_secs(5), "waited for the hanging program");
        assert!(matches!(ask("vocut", &dir.path().join("absent"), TIMEOUT), Health::NotAnswering(_)));
    }

    #[test]
    #[cfg(unix)]
    fn the_override_wins_then_the_current_release_then_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let addons = dir.path().join("addons");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(addons.join("vocut/current/bin")).unwrap();
        std::fs::create_dir_all(addons.join("roughcut/releases/v1/bin")).unwrap();
        stub(&bin, "vocut", "true");
        stub(&bin, "roughcut", "true");
        stub(&bin, "my-vocut", "true");
        stub(&addons.join("vocut/current/bin"), "vocut", "true");
        stub(&addons.join("roughcut/releases/v1/bin"), "roughcut", "true");
        let path = std::env::join_paths([&bin]).unwrap();
        let at = |a, env: Option<&str>| locate(a, env.map(OsString::from), Some(&addons), Some(&path)).map(|(_, s)| s);
        // a command the user set beats the install; an override beats both; gone again, the install
        set_command(&addons, "vocut", Some("ssh  studio   vocut")).unwrap();
        let (p, s) = locate(&VOCUT, None, Some(&addons), Some(&path)).unwrap();
        assert_eq!((p.line().as_str(), p.host(), s), ("ssh studio vocut", Some("studio"), Source::Setting));
        assert_eq!(at(&VOCUT, Some("my-vocut")), Some(Source::Env));
        set_command(&addons, "vocut", None).unwrap();
        assert_eq!(at(&VOCUT, Some("my-vocut")), Some(Source::Env));
        assert_eq!(at(&VOCUT, None), Some(Source::Installed));
        assert_eq!(at(&ROUGHCUT, None), Some(Source::Path), "a release that is not current is not installed");
        assert_eq!(locate(&ROUGHCUT, None, Some(&addons), None), None);
        // the checkout an agent made from the card's set-up prompt counts as installed; current beats it
        std::fs::create_dir_all(addons.join("roughcut/repo/bin")).unwrap();
        stub(&addons.join("roughcut/repo/bin"), "roughcut", "true");
        assert_eq!(at(&ROUGHCUT, None), Some(Source::Installed));
        std::fs::create_dir_all(addons.join("vocut/repo/bin")).unwrap();
        stub(&addons.join("vocut/repo/bin"), "vocut", "true");
        let (p, _) = locate(&VOCUT, None, Some(&addons), Some(&path)).unwrap();
        assert!(p.line().contains("vocut/current/bin"), "{}", p.line());
        // an override naming nothing is kept, so asking it says so
        let (p, s) = locate(&VOCUT, Some("/no/such/vocut".into()), Some(&addons), Some(&path)).unwrap();
        assert_eq!((p, s), (Program(vec!["/no/such/vocut".into()]), Source::Env));
        assert_eq!(p_host(&["/usr/bin/ssh", "-v", "studio", "vocut"]), Some("studio".into()), "options before the host are skipped");
        assert_eq!(p_host(&["/opt/vocut/bin/vocut"]), None, "on this machine");
    }

    #[test]
    #[cfg(unix)]
    fn a_film_room_runs_the_release_it_was_made_with() {
        let dir = tempfile::tempdir().unwrap();
        let addons = dir.path().join("addons");
        let room = dir.path().join("room");
        std::fs::create_dir_all(&room).unwrap();
        for tag in ["v0.2.0", "v0.3.0"] {
            std::fs::create_dir_all(addons.join("roughcut/releases").join(tag).join("bin")).unwrap();
            std::fs::write(addons.join("roughcut/releases").join(tag).join("bin/roughcut"), "").unwrap();
        }
        std::os::unix::fs::symlink("releases/v0.3.0", addons.join("roughcut/current")).unwrap();
        std::fs::write(room.join("film-room.json"), r#"{"chapters":3}"#).unwrap();
        assert!(roughcut_for(&addons, &room).unwrap().starts_with(addons.join("roughcut/current")), "unpinned: the current one");
        pin_release(&room, "v0.2.0").unwrap();
        assert!(std::fs::read_to_string(room.join("film-room.json")).unwrap().contains("chapters"), "the pin keeps the rest");
        assert!(roughcut_for(&addons, &room).unwrap().ends_with("releases/v0.2.0/bin/roughcut"));
        std::fs::remove_dir_all(addons.join("roughcut/releases/v0.2.0")).unwrap();
        assert!(roughcut_for(&addons, &room).is_err(), "never another version on a pinned film");
    }

    #[test]
    fn a_job_holds_its_add_on_busy_while_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_busy(dir.path(), "vocut"));
        let held = Busy::start(dir.path(), "vocut").unwrap();
        assert!(is_busy(dir.path(), "vocut"));
        drop(held);
        assert!(!is_busy(dir.path(), "vocut"));
    }

    #[test]
    fn an_update_is_offered_only_to_the_release_the_script_installs() {
        for addon in ADDONS {
            let pin = reviewed_tag(addon.key).unwrap();
            let at = |tag: &str| update_for(addon.key, Some(&Installed { tag: tag.into(), ..Installed::default() }));
            assert_eq!(at(pin), None, "{}: the reviewed release is installed", addon.key);
            // older than the pin, or a newer one put there with --newest: the script goes to the pin
            assert_eq!(at("v0.0.1").as_deref(), Some(pin));
            assert_eq!(at("v99.0.0").as_deref(), Some(pin));
            assert_eq!(update_for(addon.key, None), None, "not installed: nothing to update");
        }
        assert_eq!(reviewed_tag("tool"), None);
    }

    #[test]
    fn the_newest_tag_is_the_first_line() {
        let out = "abc\trefs/tags/v0.3.0\ndef\trefs/tags/v0.2.0\n";
        assert_eq!(newest_tag(out).as_deref(), Some("v0.3.0"));
        assert_eq!(newest_tag(""), None);
    }
}

/// The install script end to end, against a made-up add-on repo (`tools/addons/stub-addon.sh`):
/// nothing real is installed, git clones from a temp folder, and uv, ffmpeg and curl are stubs.
#[cfg(all(test, unix))]
mod script_tests {
    use super::*;

    struct Lab {
        _dir: tempfile::TempDir,
        repo: PathBuf,
        addons: PathBuf,
        path: OsString,
        script: PathBuf,
    }

    fn lab() -> Lab {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let stubs = dir.path().join("stubs");
        std::fs::create_dir_all(&stubs).unwrap();
        for p in ["uv", "ffmpeg", "curl"] {
            std::fs::write(stubs.join(p), "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(stubs.join(p), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let system = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(std::iter::once(stubs).chain(std::env::split_paths(&system))).unwrap();
        let script = dir.path().join("install-addon.sh");
        std::fs::write(&script, INSTALL_SCRIPT).unwrap();
        Lab { repo: dir.path().join("repo"), addons: dir.path().join("addons"), path, script, _dir: dir }
    }

    impl Lab {
        fn release(&self, mode: &str, tag: &str) {
            let maker = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/addons/stub-addon.sh");
            let ok = Command::new("bash").arg(maker).arg(&self.repo).args(["vocut", mode, tag]).env("PATH", &self.path).status().unwrap();
            assert!(ok.success());
        }

        /// Installs the stub's newest release: its commits are not the pinned ones, so `--newest`.
        fn install(&self) -> LastInstall {
            self.run_script(true)
        }

        fn run_script(&self, newest: bool) -> LastInstall {
            let mut cmd = Command::new("bash");
            cmd.arg(&self.script).arg("vocut").arg(&self.repo).arg(&self.addons);
            if newest {
                cmd.arg("--newest");
            }
            let ok = cmd
                .env("PATH", &self.path)
                .env_remove("TOKIGAMI_ADDON_NEWEST")
                .env_remove("TOKIGAMI_ADDON_TAG")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            let last: LastInstall = read_json(&self.addons.join("vocut/last-install.json")).expect("the script always says how it ended");
            assert_eq!(ok.success(), last.ok);
            last
        }

        fn current(&self) -> Option<String> {
            std::fs::read_link(self.addons.join("vocut/current")).ok().map(|p| p.to_string_lossy().into_owned())
        }
    }

    #[test]
    fn a_release_becomes_current_only_after_its_own_check_and_self_test_pass() {
        let lab = lab();
        lab.release("ready", "v0.1.0");
        let last = lab.install();
        assert!(last.ok, "{last:?}");
        assert_eq!(lab.current().as_deref(), Some("releases/v0.1.0"));
        let installed: Installed = read_json(&lab.addons.join("vocut/installed.json")).unwrap();
        assert_eq!((installed.tag.as_str(), installed.selftest.as_str()), ("v0.1.0", "passed"));
        let (program, source) = locate(&VOCUT, None, Some(&lab.addons), None).unwrap();
        assert_eq!(source, Source::Installed);
        assert!(matches!(ask_program("vocut", &program, TIMEOUT), Health::Ready(_)));

        // a newer release whose self-test fails stays beside it, and current does not move
        lab.release("failtest", "v0.2.0");
        let last = lab.install();
        assert!(!last.ok && last.error.contains("self-test"), "{last:?}");
        assert_eq!(lab.current().as_deref(), Some("releases/v0.1.0"));

        // a release that is not ready says what it misses and does not become current either
        lab.release("missing", "v0.3.0");
        let last = lab.install();
        assert!(!last.ok && last.step == "check", "{last:?}");
        assert_eq!(lab.current().as_deref(), Some("releases/v0.1.0"));
    }

    #[test]
    fn an_update_waits_while_a_job_of_the_add_on_runs() {
        let lab = lab();
        lab.release("ready", "v0.1.0");
        let job = Busy::start(&lab.addons, "vocut").unwrap();
        let last = lab.install();
        assert!(!last.ok && last.step == "busy", "{last:?}");
        assert_eq!(lab.current(), None);
        drop(job);
        assert!(lab.install().ok);
    }

    #[test]
    fn without_newest_only_the_pinned_commit_is_set_up() {
        let lab = lab();
        // the stub's v0.1.0 has the pinned tag's name but not its commit
        lab.release("ready", "v0.1.0");
        let last = lab.run_script(false);
        assert!(!last.ok && last.step == "download" && last.error.contains("not the reviewed"), "{last:?}");
        assert_eq!(Some(last.tag.as_str()), reviewed_tag("vocut"), "the script goes for the tag an update names");
        assert_eq!(lab.current(), None);
        assert!(!lab.addons.join("vocut/releases/v0.1.0").exists(), "a clone that missed the pin is not kept");
    }

    #[test]
    fn a_contract_the_editor_does_not_speak_never_becomes_current() {
        let lab = lab();
        lab.release("newer", "v9.0.0");
        let last = lab.install();
        assert!(!last.ok && last.error.contains("update Tokigami"), "{last:?}");
        assert_eq!(lab.current(), None);
    }
}
