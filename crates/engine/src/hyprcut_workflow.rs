//! Tokigami: the making of a film, as the Start page shows it (Jesper Makes fork, 17 Dec 2026).
//!
//! Five steps in making order: record the voice-over, VO cut, rough cut, the editor, and the agent
//! beside all of them. Each step has a plain line, a state and one action. Two of the steps are
//! programs outside the editor (`vocut`, `roughcut`) and the agent is a coding agent on the PATH,
//! so their state is what [`probe`] finds. A step that is not installed says so and what it needs;
//! it never pretends to work (AGENTS.md rule 15).
//!
//! `hyprcut.workflow` with no `step` lists the steps and their states; with a `step` it does that
//! step's action. The action belongs to the open window (`crates/ui-egui/src/hyprcut_workflow.rs`
//! answers it first); headless, only the list works.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad};
use crate::hyprcut_addons::{self as addons, Health};
use crate::{Result, Session};

/// The command id.
pub const WORKFLOW: &str = "hyprcut.workflow";

/// One part of making a film, in making order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Record,
    VoCut,
    RoughCut,
    Edit,
    Agent,
}

/// Every word the Start page's steps say about themselves, in one place: (step, name, promise).
/// The tools are called vocut and roughcut; on screen they read as the site does (/vo-cut,
/// /rough-cut). The promises keep the voice of our design notes on the philosophy, 17 Dec 2026: lowercase,
/// short, a fact and then a turn, nothing claimed the code does not do. Each passed the voice check
/// (17 Dec 2026). Labels: O, ours; record's first sentence is the line bank's 4.10 (O).
pub const COPY: [(Step, &str, &str); 5] = [
    (Step::Record, "record", "say it like you would tell a friend. every take is kept, line by line."),
    (Step::VoCut, "VO cut", "all your takes in. one clean voice-over out."),
    (Step::RoughCut, "rough cut", "your footage laid against the voice-over. you start from a cut, not an empty timeline."),
    (Step::Edit, "edit · color · export", "cut it, grade it, send it out. every frame plays."),
    (Step::Agent, "the agent", "it does the dull parts. the story is still yours. one undo takes any job back."),
];

impl Step {
    pub const ALL: [Step; 5] = [Step::Record, Step::VoCut, Step::RoughCut, Step::Edit, Step::Agent];

    /// The id the command and the automation ids use.
    pub fn key(self) -> &'static str {
        match self {
            Step::Record => "record",
            Step::VoCut => "vocut",
            Step::RoughCut => "roughcut",
            Step::Edit => "edit",
            Step::Agent => "agent",
        }
    }

    pub fn parse(s: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|step| step.key() == s)
    }

    /// The name a person reads ([`COPY`]).
    pub fn name(self) -> &'static str {
        COPY.iter().find(|(s, ..)| *s == self).map_or("", |(_, name, _)| name)
    }

    /// What it promises, in one line ([`COPY`]).
    pub fn line(self) -> &'static str {
        COPY.iter().find(|(s, ..)| *s == self).map_or("", |(.., line)| line)
    }

    /// The add-on a step outside the editor runs as (`addons/<name>/current/bin/<name>`, the agent's `addons/<name>/repo`, or on the PATH).
    pub fn program(self) -> Option<&'static str> {
        match self {
            Step::VoCut => Some("vocut"),
            Step::RoughCut => Some("roughcut"),
            _ => None,
        }
    }
}

/// How a step stands on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Built in, or found and answering ready: the action opens it.
    Ready,
    /// A program outside the editor that is not on this machine.
    NotInstalled,
    /// Its install script runs in a terminal now; the editor checks again when it ends.
    Installing,
    /// The last install failed, and an agent is here to help: the action hands it the error.
    InstallFailed,
    /// Installed, but `about --json` names something it misses (the detail names it).
    Missing,
    /// It speaks an older contract than this editor: the add-on needs its update.
    NeedsUpdate,
    /// It speaks a newer contract than this editor: Tokigami needs the update, not the add-on.
    NeedsNewerEditor,
    /// It did not answer, or not in a way the editor reads (the detail says what happened).
    Broken,
    /// No coding agent on the PATH.
    NeedsAgent,
    /// VO cut or rough cut: not set up by the editor, and an agent is here to set it up and run it
    /// (the action shows how: the folders, the prompts to paste).
    WithAgent,
    /// Rough cut's kit is a Claude Code skill (decision 5): no `claude` found.
    NeedsClaude,
    /// Works inside a film, and none is open: the action makes one.
    NeedsFilm,
    /// Record: the film has no script yet; the page shows the ways to give it one.
    NeedsScript,
    /// Not looked for yet (the check runs off the UI thread).
    Checking,
}

impl State {
    pub fn key(self) -> &'static str {
        match self {
            State::Ready => "ready",
            State::NotInstalled => "not installed",
            State::Installing => "installing",
            State::InstallFailed => "install failed",
            State::Missing => "missing a part",
            State::NeedsUpdate => "needs update",
            State::NeedsNewerEditor => "needs a newer Tokigami",
            State::Broken => "not working",
            State::NeedsAgent => "needs an agent",
            State::WithAgent => "with your agent",
            State::NeedsClaude => "needs Claude Code",
            State::NeedsFilm => "needs a film",
            State::NeedsScript => "needs a script",
            State::Checking => "checking",
        }
    }
}

/// What the action of a step in a state is called.
pub fn action(step: Step, state: State) -> &'static str {
    match (step, state) {
        (_, State::Checking) => "wait",
        // their pages are not built: the card says how your agent runs them (`how`)
        (Step::VoCut | Step::RoughCut, State::Ready | State::WithAgent) => "show how",
        (_, State::Ready) => "open",
        (_, State::NotInstalled) => "install",
        (_, State::Installing) => "check again",
        (_, State::InstallFailed) => "ask the agent",
        (_, State::NeedsUpdate) => "update",
        // nothing here can update Tokigami: look again once it is
        (_, State::NeedsNewerEditor) => "check again",
        (_, State::Missing | State::Broken) => "install again",
        (_, State::NeedsAgent | State::NeedsClaude) => "set up",
        (_, State::WithAgent) => "show how",
        (_, State::NeedsFilm) => "new film",
        (_, State::NeedsScript) => "add a script",
    }
}

/// The coding agents the agent panel can start: one table, [`crate::hyprcut_agents::KNOWN`].
use crate::hyprcut_agents::KNOWN as AGENTS;

/// The key (program) of the agent named `label` in [`AGENTS`].
pub fn agent_key(label: &str) -> Option<&'static str> {
    AGENTS.iter().find(|(_, l, _)| *l == label).map(|(k, ..)| *k)
}

/// What was found on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The add-ons as their own `about --json` answered (None: not asked yet).
    pub vocut: Option<Health>,
    pub roughcut: Option<Health>,
    /// The add-ons whose install script runs now in a terminal.
    pub installing: Vec<&'static str>,
    /// The add-ons whose last install failed (`last-install.json` says not ok), with its error.
    pub failed: Vec<(&'static str, String)>,
    /// The names of the coding agents found.
    pub agents: Vec<&'static str>,
    /// Claude Code is among them (rough cut needs it, `workflow-install-2026-12-17.md` §3).
    pub claude: bool,
    /// The open film's script and takes, as `record.state` has them (None: not looked yet).
    pub has_script: Option<bool>,
    pub has_takes: Option<bool>,
}

impl Found {
    fn health(&self, step: Step) -> Option<&Health> {
        match step {
            Step::VoCut => self.vocut.as_ref(),
            Step::RoughCut => self.roughcut.as_ref(),
            _ => None,
        }
    }

    fn failed(&self, step: Step) -> Option<&str> {
        let key = step.program()?;
        self.failed.iter().find(|(k, _)| *k == key).map(|(_, e)| e.as_str())
    }

    /// How `step` stands; `film` is whether a film is open.
    pub fn state(&self, step: Step, film: bool) -> State {
        match step {
            Step::Record | Step::Edit if !film => State::NeedsFilm,
            Step::Record if self.has_script == Some(false) && self.has_takes != Some(true) => State::NeedsScript,
            Step::Record | Step::Edit => State::Ready,
            Step::Agent if self.agents.is_empty() => State::NeedsAgent,
            Step::Agent if !film => State::NeedsFilm,
            Step::Agent => State::Ready,
            Step::VoCut | Step::RoughCut => {
                if step.program().is_some_and(|k| self.installing.contains(&k)) {
                    return State::Installing;
                }
                let tool = match self.health(step) {
                    None => State::Checking,
                    Some(Health::Ready(_)) => State::Ready,
                    Some(Health::NotInstalled) => State::NotInstalled,
                    Some(Health::Missing(_)) => State::Missing,
                    Some(Health::NeedsUpdate { editor: false, .. }) => State::NeedsUpdate,
                    Some(Health::NeedsUpdate { editor: true, .. }) => State::NeedsNewerEditor,
                    Some(Health::NotAnswering(_) | Health::Broken(_)) => State::Broken,
                };
                match tool {
                    // a failed install with an agent here: hand it the error (no agent: the script again)
                    State::NotInstalled | State::Missing | State::Broken if self.failed(step).is_some() && !self.agents.is_empty() => State::InstallFailed,
                    // decision 5: rough cut's picture choices are Claude Code's, whatever is installed
                    State::Ready | State::NotInstalled if step == Step::RoughCut && !self.claude => State::NeedsClaude,
                    // your agent sets them up and runs them, so without one they do not work
                    State::NotInstalled if self.agents.is_empty() => State::NeedsAgent,
                    State::NotInstalled => State::WithAgent,
                    _ => tool,
                }
            }
        }
    }

    /// What a state names, in plain words: what is missing and how to fix it, what failed, which
    /// side needs the update. Empty when the state word says it all.
    pub fn detail(&self, step: Step, film: bool) -> String {
        match self.state(step, film) {
            State::InstallFailed => self.failed(step).unwrap_or_default().to_string(),
            State::Missing | State::NeedsUpdate | State::NeedsNewerEditor | State::Broken => self.health(step).map(Health::detail).unwrap_or_default(),
            State::NotInstalled => self.failed(step).map(|e| format!("the last install failed: {e}")).unwrap_or_default(),
            _ => String::new(),
        }
    }
}

/// Whether a program of this name is on `path` (a PATH value). Reads the drive: never on the UI thread.
pub fn on_path(path: Option<&std::ffi::OsStr>, program: &str) -> bool {
    path.is_some_and(|paths| std::env::split_paths(paths).any(|d| d.join(program).is_file()))
}

/// Looks for the agents (a PATH read, cheap). Reads the drive: never on the UI thread.
pub fn probe_agents(found: &mut Found) {
    let path = std::env::var_os("PATH");
    let has = |p: &str| on_path(path.as_deref(), p);
    found.agents = AGENTS.iter().filter(|(p, ..)| has(p)).map(|(_, name, _)| *name).collect();
    found.claude = has("claude");
}

/// Asks both add-ons (`about --json`, each at most [`addons::TIMEOUT`]) and reads how their last
/// install ended. Starts programs: never on the UI thread.
pub fn probe_addons(found: &mut Found) {
    found.failed.clear();
    for addon in addons::ADDONS {
        let status = addons::check(addon, false);
        if let Some(last) = status.last_install.as_ref().filter(|l| !l.ok) {
            found.failed.push((addon.key, if last.error.is_empty() { format!("stopped at {}", last.step) } else { last.error.clone() }));
        }
        let slot = if addon.key == "vocut" { &mut found.vocut } else { &mut found.roughcut };
        *slot = Some(status.health);
    }
}

/// Looks for the add-ons and the agents. Starts programs: never on the UI thread.
pub fn probe() -> Found {
    let mut f = Found::default();
    probe_agents(&mut f);
    probe_addons(&mut f);
    f
}

// ----------------------------------------------------------------------------- show how

/// What the "show how" card of VO cut and rough cut points at. All of it is known without the drive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// The open film's folder, its box (`hyprcut_record::film_box`); None while the film is unsaved.
    pub film: Option<PathBuf>,
    /// Where Tokigami keeps the tools beside it (`hyprcut_addons::addons_dir`).
    pub tools: Option<PathBuf>,
    /// The command line tool beside the running editor; its `mcp` is how an agent reaches the window.
    pub cli: Option<PathBuf>,
    /// The agent's program, a key of [`AGENTS`] (`claude`, `codex`, `gemini`, `qwen`, `opencode`).
    pub agent: &'static str,
    /// Where each tool comes from (`Addon::repo_now`).
    pub vocut_repo: String,
    pub roughcut_repo: String,
}

/// The card: what Tokigami made, how to start the agent, what to paste, where it lands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct How {
    /// The folders Tokigami makes for the job (`make_folders`), each with what it is for.
    pub folders: Vec<(&'static str, PathBuf)>,
    /// Once per machine: the line that lets the agent reach this window.
    pub connect: String,
    /// Starts the agent where it works.
    pub open: String,
    /// What to paste, in order, each with a short name.
    pub prompts: Vec<(&'static str, String)>,
    /// Where the result lands.
    pub lands: &'static str,
    /// A film is open but not saved: the folders and the job prompt wait for it.
    pub needs_film: bool,
}

/// A video showing it, once one exists (none yet; the card and README leave its spot empty).
pub const VIDEO: Option<&str> = None;

/// The name the agent's MCP server is added under.
pub const MCP_NAME: &str = "tokigami";

/// `p` quoted for a shell, so a folder with a space or a quote still pastes right.
pub fn sh_quote(p: &str) -> String {
    format!("'{}'", p.replace('\'', r"'\''"))
}

fn shown(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The card of `step` (VO cut and rough cut only).
pub fn how(step: Step, at: &Places) -> Option<How> {
    if !matches!(step, Step::VoCut | Step::RoughCut) {
        return None;
    }
    let tools = at.tools.clone().unwrap_or_else(|| PathBuf::from("~/.local/share/tokigami/addons"));
    let vocut = tools.join("vocut").join("repo");
    let roughcut = tools.join("roughcut").join("repo");
    let cli = at.cli.as_deref().map_or_else(|| "tokigami-cli".to_string(), |c| sh_quote(&shown(c)));
    // rough cut's picture choices are Claude Code's, so its card connects Claude Code
    let agent = if step == Step::RoughCut { "claude" } else { at.agent };
    let connect =
        crate::hyprcut_agents::mcp_line(agent, MCP_NAME, &cli).or_else(|| crate::hyprcut_agents::mcp_line("claude", MCP_NAME, &cli)).unwrap_or_default();
    let set_up_vocut = format!(
        "Set up vocut for Tokigami. Clone the newest release of {repo} (its main branch if it has no release) into {dir} and run its bin/setup, as its README says. \
         On Omarchy or Arch the packages it needs are uv and ffmpeg from pacman: ask me before anything needs sudo. Then run it once on its own example (examples/synthetic) to check it works. \
         Keep vocut itself in that folder; its models and caches can go where its setup puts them.",
        repo = at.vocut_repo,
        dir = shown(&vocut),
    );
    let mut how = How { connect, needs_film: at.film.is_none(), ..How::default() };
    let Some(film) = at.film.as_deref() else {
        how.open = agent.to_string();
        how.prompts = vec![("set up vocut", set_up_vocut)];
        if step == Step::RoughCut {
            how.prompts.push(("set up roughcut", set_up_roughcut(at, &roughcut, &vocut)));
        }
        how.lands = "Save your film first: Tokigami makes its folders beside it.";
        return Some(how);
    };
    let takes = crate::hyprcut_record::out_dir(film);
    let script = crate::hyprcut_record::script_dir(film);
    let into_tokigami = format!(
        "Then put it on my timeline: import it from where it is into the film open in Tokigami as a new sequence, through the {MCP_NAME} MCP server, and tell me the sequence's name. Never change a sequence I made. \
         If you can't reach Tokigami, tell me the file's full path and I'll drop it on Tokigami myself."
    );
    match step {
        Step::VoCut => {
            let out = crate::hyprcut_box::box_subdir(film, crate::hyprcut_box::Role::VoCut); // film folder
            how.folders = vec![("the script", script.clone()), ("your takes", takes.clone()), ("the VO cut", out.clone()), ("vocut itself", vocut.clone())];
            how.open = format!("cd {} && {}", sh_quote(&shown(film)), at.agent);
            how.prompts = vec![
                ("set up vocut", set_up_vocut),
                (
                    "make a VO cut",
                    format!(
                        "Make a VO cut of my takes with vocut ({dir}; if it is not set up there yet, set it up first from {repo}). \
                         The script is in {script}, the takes are in {takes} (Tokigami's recorder puts one WAV per take there, a folder per chapter). Write the result to {out}. {into_tokigami}",
                        dir = shown(&vocut),
                        repo = at.vocut_repo,
                        script = shown(&script),
                        takes = shown(&takes),
                        out = shown(&out),
                    ),
                ),
            ];
            how.lands = "It lands on your timeline as a new sequence: the cut voice-over, pointing at your own takes.";
        }
        _ => {
            let footage = crate::hyprcut_box::box_subdir(film, crate::hyprcut_box::Role::Footage); // film folder
            let room = crate::hyprcut_box::box_subdir(film, crate::hyprcut_box::Role::RoughCut); // film folder
            how.folders = vec![
                ("the script", script.clone()),
                ("your takes", takes.clone()),
                ("your footage", footage.clone()),
                ("the rough cut", room.clone()),
                ("roughcut itself", roughcut.clone()),
            ];
            how.open = format!("cd {} && claude", sh_quote(&shown(film)));
            how.prompts = vec![
                ("set up roughcut", set_up_roughcut(at, &roughcut, &vocut)),
                (
                    "make a rough cut",
                    format!(
                        "Make a rough cut of my film with roughcut ({dir}; set it up first if it is not there). Make its film room at {room} with its bin/film-room: \
                         the footage is in {footage} (if that folder is empty, ask me where my footage is), the script is in {script}, the takes are in {takes}. \
                         Then work in the film room by its CLAUDE.md and its rough-cut skill: start the film, chapter 1 only, and ask me the brief questions first. \
                         When chapter 1 is cut, build its timeline. {into_tokigami}",
                        dir = shown(&roughcut),
                        room = shown(&room),
                        footage = shown(&footage),
                        script = shown(&script),
                        takes = shown(&takes),
                    ),
                ),
            ];
            how.lands = "Chapter 1 lands on your timeline as a new sequence. It runs on your Claude plan: one chapter first, and watch what it costs.";
        }
    }
    Some(how)
}

fn set_up_roughcut(at: &Places, roughcut: &Path, vocut: &Path) -> String {
    format!(
        "Set up roughcut for Tokigami. Clone the newest release of {repo} (its main branch if it has no release) into {dir} and run its bin/setup, as its README says. \
         It needs vocut: use the one in {vocut}, and if it is not there, set vocut up there first from {vocut_repo}. \
         On Omarchy or Arch ask me before anything needs sudo. Keep roughcut itself in that folder.",
        repo = at.roughcut_repo,
        dir = shown(roughcut),
        vocut = shown(vocut),
        vocut_repo = at.vocut_repo,
    )
}

/// The command line tool for an agent's MCP setup, from the running editor's own path: beside it,
/// and through `current` when the editor runs from an installed release (`releases/<v>/bin`), so
/// the line still works after an update removes that release.
pub fn cli_beside(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let release = bin.parent()?;
    let releases = release.parent()?;
    let bin = if releases.file_name().is_some_and(|n| n == "releases") { releases.parent()?.join("current").join("bin") } else { bin.to_path_buf() };
    Some(bin.join("filmcraft-cli"))
}

/// Makes the folders of `how` that are missing. Touches the drive: never on the UI thread.
pub fn make_folders(how: &How) -> std::io::Result<()> {
    for (_, dir) in &how.folders {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

impl How {
    pub fn to_json(&self) -> Value {
        json!({
            "folders": self.folders.iter().map(|(what, p)| json!({"what": what, "path": shown(p)})).collect::<Vec<_>>(),
            "connect": self.connect,
            "letAgentsIn": "Settings › AI Integrations › Let AI agents use this window",
            "open": self.open,
            "prompts": self.prompts.iter().map(|(name, text)| json!({"name": name, "text": text})).collect::<Vec<_>>(),
            "lands": self.lands,
            "needsFilm": self.needs_film,
            "video": VIDEO,
        })
    }
}

/// The steps and their states, as the command answers. `None` is "not looked yet".
pub fn report(found: Option<&Found>, film: bool) -> Value {
    let steps: Vec<Value> = Step::ALL
        .into_iter()
        .map(|step| {
            let state = found.map_or(State::Checking, |f| f.state(step, film));
            let detail = found.map(|f| f.detail(step, film)).unwrap_or_default();
            json!({"step": step.key(), "name": step.name(), "does": step.line(), "state": state.key(), "detail": detail, "action": action(step, state)})
        })
        .collect();
    json!({
        "steps": steps,
        "film": film,
        "agents": found.map(|f| f.agents.clone()).unwrap_or_default(),
        "hasScript": found.and_then(|f| f.has_script),
        "hasTakes": found.and_then(|f| f.has_takes),
    })
}

/// The View toggle that keeps the Record tab in the top bar for every film.
pub const RECORD_TAB: &str = "hyprcut.recordTab";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: RECORD_TAB,
            label: "Record Tab",
            menu: &["View"],
            shortcut: None,
            params: r#"{"show":bool?}  (switches when left out; off, the tab shows only for a film with a script or takes)"#,
            enabled: always,
            run: record_tab_headless,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
        CommandSpec {
            id: WORKFLOW,
            label: "Making a Film",
            menu: &[],
            shortcut: None,
            params: r#"{"step":"record"|"vocut"|"roughcut"|"edit"|"agent"?}  (left out: the steps and how each stands; given: do its action)"#,
            enabled: always,
            run: headless,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
    ]
}

fn record_tab_headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(RECORD_TAB, "the Record tab belongs to the open window; there is none here"))
}

fn headless(s: &mut Session, params: &Value) -> Result<Value> {
    if params.get("step").is_some_and(|s| !s.is_null()) {
        return Err(bad(WORKFLOW, "a step's action belongs to the open window; there is none here"));
    }
    let mut found = probe();
    (found.has_script, found.has_takes) = crate::hyprcut_record::uses(s);
    Ok(report(Some(&found), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyprcut_addons::About;

    fn ready() -> Option<Health> {
        Some(Health::Ready(About { tool: "vocut".into(), version: "0.2.0".into(), contract: 1, ready: true, ..About::default() }))
    }

    fn all() -> Found {
        Found { vocut: ready(), roughcut: ready(), agents: vec!["Claude Code"], claude: true, ..Found::default() }
    }

    #[test]
    fn a_step_outside_the_editor_is_ready_only_when_it_answers_ready() {
        let none = Found { vocut: Some(Health::NotInstalled), roughcut: Some(Health::NotInstalled), ..Found::default() };
        for step in [Step::VoCut, Step::RoughCut, Step::Agent] {
            assert_ne!(none.state(step, true), State::Ready, "{step:?} claims to work with nothing installed");
            assert_eq!(all().state(step, true), State::Ready);
        }
        // and what is built in works either way
        assert_eq!(none.state(Step::Record, true), State::Ready);
        assert_eq!(none.state(Step::Edit, true), State::Ready);
        // not asked yet is not "not installed"
        assert_eq!(Found::default().state(Step::VoCut, true), State::Checking);
    }

    #[test]
    fn every_way_an_add_on_fails_is_its_own_state_with_its_reason() {
        let missing = Health::Missing(About {
            tool: "vocut".into(),
            contract: 1,
            missing: vec![addons::Missing { what: "models".into(), why: String::new(), fix: "bin/setup --models-only".into() }],
            ..About::default()
        });
        let cases = [
            (Health::NotAnswering("no answer in 5 s".into()), State::Broken, "5 s"),
            (Health::Broken("about --json gave no JSON".into()), State::Broken, "JSON"),
            (Health::NeedsUpdate { contract: 9, version: "v9".into(), editor: true }, State::NeedsNewerEditor, "update Tokigami"),
            (Health::NeedsUpdate { contract: 0, version: "v0".into(), editor: false }, State::NeedsUpdate, "update it"),
            (missing, State::Missing, "models"),
        ];
        for (health, state, says) in cases {
            let f = Found { vocut: Some(health), ..all() };
            assert_eq!(f.state(Step::VoCut, true), state);
            assert!(f.detail(Step::VoCut, true).contains(says), "{state:?}: {}", f.detail(Step::VoCut, true));
            assert_ne!(action(Step::VoCut, state), "learn how");
        }
    }

    #[test]
    fn a_failed_install_goes_to_the_agent_only_when_there_is_one() {
        let failed = Found { vocut: Some(Health::NotInstalled), failed: vec![("vocut", "pacman did not install uv".into())], ..all() };
        assert_eq!(failed.state(Step::VoCut, true), State::InstallFailed);
        assert!(failed.detail(Step::VoCut, true).contains("pacman"));
        let alone = Found { agents: vec![], claude: false, ..failed };
        assert_eq!(alone.state(Step::VoCut, true), State::NeedsAgent, "no agent: get one first, the tools run through it");
        // while the terminal runs, it is installing whatever the last answer was
        let running = Found { installing: vec!["vocut"], ..alone };
        assert_eq!(running.state(Step::VoCut, true), State::Installing);
    }

    #[test]
    fn what_works_inside_a_film_asks_for_one_when_none_is_open() {
        let f = Found { agents: vec!["Codex"], claude: false, ..all() };
        for step in [Step::Record, Step::Edit, Step::Agent] {
            assert_eq!(f.state(step, false), State::NeedsFilm, "{step:?}");
        }
        // the tools outside the editor do not need one
        assert_eq!(f.state(Step::VoCut, false), State::Ready);
    }

    #[test]
    fn rough_cut_with_only_another_agent_asks_for_claude_code() {
        let codex = Found { agents: vec!["Codex"], claude: false, ..all() };
        assert_eq!(codex.state(Step::RoughCut, true), State::NeedsClaude);
        assert_eq!(codex.state(Step::Agent, true), State::Ready);
        // not set up and no Claude Code: Claude Code first, it is what sets rough cut up
        let bare = Found { roughcut: Some(Health::NotInstalled), ..codex.clone() };
        assert_eq!(bare.state(Step::RoughCut, true), State::NeedsClaude);
        // VO cut runs with any agent
        let vo = Found { vocut: Some(Health::NotInstalled), ..codex };
        assert_eq!(vo.state(Step::VoCut, true), State::WithAgent);
    }

    #[test]
    fn record_asks_for_a_script_only_when_the_film_has_neither_script_nor_takes() {
        let f = |s, t| Found { has_script: s, has_takes: t, ..all() }.state(Step::Record, true);
        assert_eq!(f(Some(false), Some(false)), State::NeedsScript);
        assert_eq!(f(Some(true), Some(false)), State::Ready);
        assert_eq!(f(Some(false), Some(true)), State::Ready, "takes without a script still listen back");
        assert_eq!(f(None, None), State::Ready, "not looked yet: no false alarm");
    }

    fn places(film: Option<&str>) -> Places {
        Places {
            film: film.map(PathBuf::from),
            tools: Some(PathBuf::from("/home/u/.local/share/tokigami/addons")),
            cli: Some(PathBuf::from("/home/u/.local/lib/tokigami/current/bin/filmcraft-cli")),
            agent: "claude",
            vocut_repo: "https://example.org/vocut".into(),
            roughcut_repo: "https://example.org/roughcut".into(),
        }
    }

    #[test]
    fn the_card_names_real_folders_and_leaves_no_hole_to_fill() {
        let at = places(Some("/films/Bob's door"));
        for step in [Step::VoCut, Step::RoughCut] {
            let how = how(step, &at).expect("a card");
            assert!(!how.needs_film && !how.folders.is_empty());
            for (_, dir) in &how.folders {
                assert!(
                    dir.starts_with("/films/Bob's door") || dir.starts_with("/home/u/.local/share/tokigami/addons"),
                    "{dir:?} is outside the film and the tools"
                );
            }
            let takes = crate::hyprcut_record::out_dir(Path::new("/films/Bob's door"));
            let job = &how.prompts.last().expect("a job prompt").1;
            assert!(job.contains(&*takes.to_string_lossy()), "the job names the real takes folder: {job}");
            for (_, text) in &how.prompts {
                assert!(!text.contains('{') && !text.contains('<'), "a hole left in: {text}");
            }
            assert!(how.connect.contains("/home/u/.local/lib/tokigami/current/bin/filmcraft-cli"), "the cli beside this editor");
        }
        // no film saved: only setting up, and it says to save first
        let early = how(Step::VoCut, &places(None)).unwrap();
        assert!(early.needs_film && early.folders.is_empty());
        assert!(early.prompts.iter().all(|(name, _)| name.starts_with("set up")));
        assert!(how(Step::Edit, &at).is_none());
    }

    #[test]
    fn the_vo_cut_card_connects_every_known_agent_its_own_way() {
        let mut lines = Vec::new();
        for &(key, ..) in AGENTS {
            let at = Places { agent: key, ..places(Some("/films/door")) };
            let how = how(Step::VoCut, &at).expect("a card");
            assert!(how.connect.starts_with(&format!("{key} mcp add")), "{key}: {}", how.connect);
            assert!(how.connect.contains(MCP_NAME) && how.connect.contains("filmcraft-cli' mcp"), "{key}: {}", how.connect);
            assert!(!how.connect.contains('{'), "a hole left in: {}", how.connect);
            assert!(how.open.ends_with(key), "{key} starts in the film: {}", how.open);
            lines.push(how.connect);
        }
        lines.dedup();
        assert_eq!(lines.len(), AGENTS.len(), "each agent has its own line");
        // rough cut's picture choices are Claude Code's, whoever else is installed
        let rough = how(Step::RoughCut, &Places { agent: "gemini", ..places(Some("/films/door")) }).unwrap();
        assert!(rough.connect.starts_with("claude mcp add"), "{}", rough.connect);
        assert_eq!(agent_key("Gemini CLI"), Some("gemini"));
    }

    #[test]
    fn the_cli_line_survives_an_update() {
        let installed = cli_beside(Path::new("/home/u/.local/lib/tokigami/releases/0.1.0/bin/filmcraft")).unwrap();
        assert_eq!(installed, Path::new("/home/u/.local/lib/tokigami/current/bin/filmcraft-cli"));
        let built = cli_beside(Path::new("/src/tokigami/target/release/filmcraft")).unwrap();
        assert_eq!(built, Path::new("/src/tokigami/target/release/filmcraft-cli"));
    }

    #[test]
    fn a_quoted_folder_pastes_back_as_itself() {
        for p in ["/films/Bob's door", "/films/a b", "/films/$HOME `x`"] {
            let out = std::process::Command::new("sh").arg("-c").arg(format!("printf %s {}", sh_quote(p))).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), p);
        }
    }

    #[test]
    fn the_card_makes_its_folders() {
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("my film");
        let at = Places { film: Some(film.clone()), tools: Some(dir.path().join("tools")), ..places(None) };
        let how = how(Step::RoughCut, &at).unwrap();
        make_folders(&how).unwrap();
        assert!(how.folders.iter().all(|(_, d)| d.is_dir()));
        make_folders(&how).expect("a second time is fine");
    }

    #[test]
    fn a_step_that_does_not_work_offers_a_way_to_get_it_never_open() {
        let none = Found { vocut: Some(Health::NotInstalled), roughcut: Some(Health::NotInstalled), has_script: Some(false), ..Found::default() };
        for film in [true, false] {
            for step in Step::ALL {
                let state = none.state(step, film);
                if state != State::Ready {
                    assert_ne!(action(step, state), "open", "{step:?}");
                }
            }
        }
    }
}
