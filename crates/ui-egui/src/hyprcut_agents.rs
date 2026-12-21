//! The agents the panel can start (Jesper Makes fork, 17 Dec 2026): one table, [`AGENTS`].
//!
//! Tokigami goes to other Omarchy users, and each has their own taste in coding agents. So the
//! panel is not tied to one: every agent is a row here that says what its program is called, how
//! to start it headless with the editor's plug and nothing else, how to read what it prints, where
//! its models come from, how to install it and how to sign in. A new agent is a new row.
//!
//! The one rule every row keeps: the agent may run editor commands and read files, nothing else.
//! No shell, no writing, no web. An agent whose own docs do not show a way to shut those off is not
//! in the table. What was checked, with sources: our design notes on choosing the agents, 17 Dec 2026.

use std::path::Path;

use serde_json::{Value, json};

use super::{BRIEF, Line, Plug, Request, describe_call};

/// One agent program.
pub struct AgentSpec {
    /// The key kept in the choice file and used in command ids (`claude`, `codex`): Omarchy's own
    /// name for the agent (`omarchy-install-ai-cli <key>`).
    pub key: &'static str,
    /// The name a person reads.
    pub label: &'static str,
    /// The program on the PATH.
    pub program: &'static str,
    /// An environment variable that may name another program to start instead.
    pub program_env: Option<&'static str>,
    /// The arguments, environment and config files for one request.
    pub launch: fn(&Request) -> Launch,
    /// What one line of its output adds to the panel, and the conversation id when it names one.
    pub read: fn(&str) -> (Vec<Line>, Option<String>),
    /// Where its models come from.
    pub models: Models,
    /// Ways to install it, best first; the first whose tool is on the PATH is offered.
    pub install: &'static [Install],
    /// The command that signs in, run in a terminal the user sees. None: it signs in on first use.
    pub login: Option<&'static str>,
    /// Its own docs, for the person who wants to read first.
    pub docs: &'static str,
    /// A word of warning the panel shows beside it (how sure we are of its limits).
    pub note: Option<&'static str>,
}

impl std::fmt::Debug for AgentSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.key)
    }
}

impl PartialEq for AgentSpec {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for AgentSpec {}

/// The program, arguments, environment and files for one request.
#[derive(Debug, Default)]
pub struct Launch {
    pub args: Vec<String>,
    /// Extra environment for the agent (the editor's own environment is passed on as it is).
    pub env: Vec<(String, String)>,
    /// Files to write first into the folder the agent starts in: (name, contents).
    pub files: Vec<(String, String)>,
    /// The request on stdin, for one too long for an argument (RE-08).
    pub stdin: Option<String>,
}

/// Linux takes at most 128 KiB in one argument; a request with long story notes is more. Text
/// over this many bytes goes on stdin or into a file instead.
pub const ARG_LIMIT: usize = 100_000;

/// The request as an argument, or, when it is too long for one, a short request that points at a
/// file holding it (for agents that read files with their own read tool), and that file.
fn as_argument_or_file(r: &Request, text: String) -> (String, Option<(String, String)>) {
    if text.len() < ARG_LIMIT {
        return (text, None);
    }
    let path = r.dir.join(REQUEST_FILE);
    let pointer = format!(
        "The request is long, so it is in the file {} (the folder you were started in). Read all of it first with your read tool, then do what it asks.",
        path.display()
    );
    (pointer, Some((REQUEST_FILE.to_string(), text)))
}

/// Where a long request is written for the agent to read.
const REQUEST_FILE: &str = "request.txt";

/// Where an agent's model list comes from.
pub enum Models {
    /// A fixed list of its own names (with "default" in front, always).
    Fixed(&'static [&'static str]),
    /// A file the agent keeps for itself, read by this function.
    Cache(fn() -> Vec<String>),
    /// A command that prints them (run on a worker, never on the window's thread), and its reader.
    Command(&'static [&'static str], fn(&str) -> Vec<String>),
}

/// One way to install an agent.
pub struct Install {
    /// The program this way needs on the PATH (`omarchy-install-ai-cli`, `pacman`, `npm`, `curl`).
    pub needs: &'static str,
    /// The command, as the user sees it and as the terminal runs it.
    pub command: &'static str,
}

/// Every agent the panel knows, Claude Code first (the default).
pub static AGENTS: &[AgentSpec] = &[
    AgentSpec {
        key: "claude",
        label: "Claude Code",
        program: "claude",
        program_env: Some("HYPRCUT_AGENT"),
        launch: claude_launch,
        read: read_claude,
        models: Models::Fixed(&["fable", "opus", "sonnet", "haiku"]),
        install: &[
            Install { needs: "omarchy-install-ai-cli", command: "omarchy-install-ai-cli claude" },
            Install { needs: "curl", command: "curl -fsSL https://claude.ai/install.sh | bash" },
        ],
        login: Some("claude"),
        docs: "https://code.claude.com/docs/en/headless",
        note: None,
    },
    AgentSpec {
        key: "codex",
        label: "Codex",
        program: "codex",
        program_env: None,
        launch: codex_launch,
        read: read_codex,
        models: Models::Cache(codex_models),
        install: &[
            Install { needs: "omarchy-install-ai-cli", command: "omarchy-install-ai-cli codex" },
            Install { needs: "npm", command: "npm install -g @openai/codex" },
        ],
        login: Some("codex login"),
        docs: "https://developers.openai.com/codex/noninteractive",
        note: None,
    },
    AgentSpec {
        key: "gemini",
        label: "Gemini CLI",
        program: "gemini",
        program_env: None,
        launch: gemini_launch,
        read: read_gemini,
        models: Models::Fixed(&["auto", "pro", "flash", "flash-lite"]),
        install: &[
            Install { needs: "pacman", command: "sudo pacman -S --needed gemini-cli" },
            Install { needs: "npm", command: "npm install -g @google/gemini-cli" },
        ],
        login: Some("gemini"),
        docs: "https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/headless.md",
        note: None,
    },
    AgentSpec {
        key: "qwen",
        label: "Qwen Code",
        program: "qwen",
        program_env: None,
        launch: qwen_launch,
        read: read_claude,
        models: Models::Fixed(&[]),
        install: &[
            Install { needs: "omarchy-install-ai-cli", command: "omarchy-install-ai-cli qwen" },
            Install { needs: "pacman", command: "sudo pacman -S --needed qwen-code" },
            Install { needs: "npm", command: "npm install -g @qwen-code/qwen-code@latest" },
        ],
        login: Some("qwen"),
        docs: "https://github.com/QwenLM/qwen-code/blob/main/docs/users/features/headless.md",
        note: None,
    },
    AgentSpec {
        key: "opencode",
        label: "opencode",
        program: "opencode",
        program_env: None,
        launch: opencode_launch,
        read: read_opencode,
        models: Models::Command(&["models"], models_by_line),
        install: &[
            Install { needs: "omarchy-install-ai-cli", command: "omarchy-install-ai-cli opencode" },
            Install { needs: "pacman", command: "sudo pacman -S --needed opencode" },
            Install { needs: "curl", command: "curl -fsSL https://opencode.ai/v2/install | bash" },
        ],
        login: Some("opencode auth login"),
        docs: "https://opencode.ai/docs/cli/",
        note: Some("Its limits are read from its source, not yet tried with Tokigami."),
    },
];

/// The agent with this key.
pub fn find(key: &str) -> Option<&'static AgentSpec> {
    AGENTS.iter().find(|a| a.key == key)
}

/// The default agent: the first row.
pub fn default_agent() -> &'static AgentSpec {
    &AGENTS[0]
}

impl AgentSpec {
    /// The program to start: what `program_env` names, else its own.
    pub fn program_now(&self) -> String {
        self.program_env.and_then(|v| std::env::var(v).ok()).filter(|s| !s.is_empty()).unwrap_or_else(|| self.program.to_string())
    }

    /// The way to install it on this computer: the first whose tool is on the PATH.
    pub fn install_here(&self) -> Option<&'static Install> {
        self.install.iter().find(|i| on_path(i.needs))
    }

    /// Its models, when they need no program run (a fixed list or a cache file).
    pub fn models_now(&self) -> Option<Vec<String>> {
        match &self.models {
            Models::Fixed(list) => Some(list.iter().map(|m| m.to_string()).collect()),
            Models::Cache(read) => Some(read()),
            Models::Command(..) => None,
        }
    }
}

/// Whether a program of this name is on the PATH (a path with a slash is looked at as it is).
/// Omarchy's account dispatchers are not the agent itself, so they do not count.
pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| on_path_in(&paths, program))
}

/// [`on_path`] for a PATH given.
pub fn on_path_in(paths: &std::ffi::OsStr, program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::split_paths(paths).filter(|d| !d.ends_with("omarchy/agent-accounts/bin")).any(|d| d.join(program).is_file())
}

// ---- install and sign in, in a terminal the user sees

/// A string as one shell word, in single quotes.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The script a terminal runs: it shows the command, waits for Enter (Ctrl+C stops), then runs it.
/// So even when an agent or a script asks for an install, a person starts it.
pub fn confirm_script(what: &str, command: &str) -> String {
    format!(
        "printf '\\n  %s\\n\\n  Tokigami will run:\\n\\n      %s\\n\\n' {} {}; read -rp '  Press Enter to start, or Ctrl+C to stop. ' _ || exit 130; {command}",
        sh_quote(what),
        sh_quote(command)
    )
}

/// The terminal that runs `script`, as program and arguments: `HYPRCUT_TERMINAL` when set (the
/// lab's stub), else Omarchy's floating terminal (it shows Done or Failed and waits), else the
/// desktop's default terminal. None: no terminal was found.
pub fn terminal(script: &str) -> Option<(String, Vec<String>)> {
    let var = |name| std::env::var(name).ok().filter(|t: &String| !t.is_empty());
    terminal_from(script, var("HYPRCUT_TERMINAL"), var("TERMINAL"), on_path)
}

/// [`terminal`] with the environment given: the override, `$TERMINAL`, and what is on the PATH.
pub fn terminal_from(script: &str, chosen: Option<String>, default: Option<String>, here: impl Fn(&str) -> bool) -> Option<(String, Vec<String>)> {
    // without Omarchy's wrapper the window would close at once: wait for a key at the end
    let held = format!("{script}; code=$?; echo; read -rp '  Press Enter to close. ' _; exit $code");
    if let Some(t) = chosen {
        return Some((t, vec!["-e".into(), "bash".into(), "-c".into(), held]));
    }
    const OMARCHY: &str = "omarchy-launch-floating-terminal-with-presentation";
    if here(OMARCHY) {
        return Some((OMARCHY.into(), vec![script.to_string()]));
    }
    let program =
        ["xdg-terminal-exec".to_string()].into_iter().chain(default).chain(["alacritty", "ghostty", "kitty", "foot"].map(String::from)).find(|t| here(t))?;
    Some((program, vec!["-e".into(), "bash".into(), "-c".into(), held]))
}

/// The plug as a stdio MCP server. Started with `--control` (the launcher):
/// `filmcraft-cli mcp --bridge 127.0.0.1:PORT`. Otherwise the window's agent link, which Settings ›
/// AI Integrations turns on: plain `filmcraft-cli mcp`, which finds this window by the connection
/// file in its data folder, and says so rather than open another window when it is gone.
pub(crate) fn plug_args(r: &Request) -> Vec<String> {
    match r.plug {
        Plug::Bridge(port) => vec!["mcp".into(), "--bridge".into(), format!("127.0.0.1:{port}")],
        Plug::Window(dir) => {
            let mut args: Vec<String> = ["mcp", "--when-closed", "error"].map(String::from).into();
            if let Some(dir) = dir {
                args.extend(["--data-dir".into(), dir.to_string_lossy().into_owned()]);
            }
            args
        }
    }
}

// ---- Claude Code

fn claude_launch(r: &Request) -> Launch {
    let plug = json!({"mcpServers": {"tokigami": {"command": r.cli, "args": plug_args(r)}}});
    // `-p` with no prompt after it reads the prompt from stdin: a long request goes there
    let stdin = (r.prompt.len() >= ARG_LIMIT).then(|| r.prompt.to_string());
    let mut args: Vec<String> = vec!["-p".into()];
    if stdin.is_none() {
        args.push(r.prompt.to_string());
    }
    args.extend(["--output-format", "stream-json", "--verbose", "--strict-mcp-config", "--mcp-config"].map(String::from));
    args.push(plug.to_string());
    // built-in tools: reading only (a long answer from the editor lands in a file); no shell, no writing
    args.extend(["--tools", "Read,Grep", "--allowedTools", "mcp__tokigami,Read,Grep", "--append-system-prompt", BRIEF].map(String::from));
    if let Some(model) = &r.choice.model {
        args.extend(["--model".to_string(), model.clone()]);
    }
    if let Some(id) = r.resume {
        args.extend(["--resume".to_string(), id.to_string()]);
    }
    Launch { args, stdin, ..Launch::default() }
}

/// Claude Code's `stream-json`: assistant messages with text and tool calls, then a result.
fn read_claude(line: &str) -> (Vec<Line>, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return (Vec::new(), None) };
    let session = v.get("session_id").and_then(Value::as_str).map(str::to_string);
    let mut out = Vec::new();
    match v.get("type").and_then(Value::as_str) {
        Some("assistant") => {
            for block in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let text = block.get("text").and_then(Value::as_str).unwrap_or_default().trim();
                        if !text.is_empty() {
                            out.push(Line::Agent(text.to_string()));
                        }
                    }
                    Some("tool_use") => out.push(Line::Did(describe(block))),
                    _ => {}
                }
            }
        }
        Some("result") if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) => {
            let why = v.get("result").and_then(Value::as_str).unwrap_or("the agent stopped with an error");
            out.push(Line::Problem(why.to_string()));
        }
        _ => {}
    }
    (out, session)
}

/// One tool call of Claude's stream in a few words.
fn describe(block: &Value) -> String {
    let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
    let tool = name.rsplit("__").next().unwrap_or(name);
    describe_call(tool, name.contains("tokigami"), block.get("input").unwrap_or(&Value::Null))
}

/// The read-only tools an agent may keep: a call to one is shown as the tool, not as an editor command.
const READ_TOOLS: &[&str] = &["read_file", "read_many_files", "glob", "grep_search", "list_directory", "read", "grep", "Read", "Grep", "Glob"];

/// A tool name without its MCP prefix (`mcp__tokigami__x`, `mcp_tokigami_x`, `tokigami_x` are `x`),
/// and whether it is the editor's.
fn editor_tool(name: &str) -> (&str, bool) {
    for prefix in ["mcp__tokigami__", "mcp_tokigami_", "tokigami__", "tokigami_"] {
        if let Some(tool) = name.strip_prefix(prefix) {
            return (tool, true);
        }
    }
    (name, !READ_TOOLS.contains(&name))
}

/// The request with the brief in front, for agents with no flag that adds to their own
/// instructions; a carried-on conversation has it already.
fn briefed(r: &Request) -> String {
    match r.resume {
        Some(_) => r.prompt.to_string(),
        None => format!("{BRIEF}\n\n{}", r.prompt),
    }
}

/// The plug as the `mcpServers` entry Gemini CLI and Qwen Code read. The token file is named again:
/// Gemini keeps variables called `*TOKEN*` from an MCP server unless its entry names them (AG-12:
/// the agent has the token's file, never the token).
fn plug_entry(r: &Request) -> Value {
    json!({"mcpServers": {"tokigami": {
        "command": r.cli,
        "args": plug_args(r),
        "env": {"FILMCRAFT_CONTROL_TOKEN_FILE": "$FILMCRAFT_CONTROL_TOKEN_FILE"},
        "trust": true,
    }}})
}

// ---- Gemini CLI

/// Gemini reads the plug and a list of the only built-in tools it may use from a system settings
/// file of ours (`GEMINI_CLI_SYSTEM_SETTINGS_PATH`); an admin policy denies the shell, writing and
/// the web by name a second time, and only our server is let in.
fn gemini_launch(r: &Request) -> Launch {
    let settings = r.dir.join("gemini").join("settings.json");
    let policy = r.dir.join("gemini").join("policy.toml");
    let mut config = plug_entry(r);
    config["tools"] = json!({"core": ["read_file", "read_many_files", "glob", "grep_search", "list_directory"]});
    let rules = "[[rule]]\ntoolName = [\"run_shell_command\", \"write_file\", \"replace\", \"web_fetch\", \"google_web_search\"]\ndecision = \"deny\"\npriority = 999\n\n[[rule]]\nmcpName = \"tokigami\"\ndecision = \"allow\"\npriority = 900\n";
    let (prompt, request) = as_argument_or_file(r, briefed(r));
    let mut args: Vec<String> = vec!["-p".into(), prompt];
    args.extend(["-o", "stream-json", "--approval-mode", "default", "--allowed-mcp-server-names", "tokigami", "--admin-policy"].map(String::from));
    args.push(policy.to_string_lossy().into_owned());
    if let Some(model) = &r.choice.model {
        args.extend(["-m".to_string(), model.clone()]);
    }
    if let Some(id) = r.resume {
        args.extend(["-r".to_string(), id.to_string()]);
    }
    Launch {
        args,
        env: vec![("GEMINI_CLI_SYSTEM_SETTINGS_PATH".into(), settings.to_string_lossy().into_owned())],
        files: [("gemini/settings.json".into(), config.to_string()), ("gemini/policy.toml".into(), rules.into())].into_iter().chain(request).collect(),
        stdin: None,
    }
}

/// Gemini's `stream-json`: init (with the session id), message (the answer, in pieces), tool_use,
/// error and result.
fn read_gemini(line: &str) -> (Vec<Line>, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return (Vec::new(), None) };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let out = match v["type"].as_str() {
        Some("init") => return (Vec::new(), v["session_id"].as_str().map(str::to_string)),
        Some("message") if v["role"].as_str() == Some("assistant") => {
            let words = text(&v["content"]);
            match v["delta"].as_bool() {
                Some(true) => Some(Line::More(words)),
                _ => Some(Line::Agent(words.trim().to_string())).filter(|l| *l != Line::Agent(String::new())),
            }
        }
        Some("tool_use") => {
            let (tool, editor) = editor_tool(v["tool_name"].as_str().unwrap_or("tool"));
            Some(Line::Did(describe_call(tool, editor, &v["parameters"])))
        }
        Some("error") if v["severity"].as_str() != Some("warning") => Some(Line::Problem(text(&v["message"]))),
        Some("result") if v["status"].as_str() == Some("error") => {
            Some(Line::Problem(v["error"]["message"].as_str().unwrap_or("the agent stopped with an error").to_string()))
        }
        _ => None,
    };
    (out.into_iter().collect(), None)
}

// ---- Qwen Code (its stream is shaped like Claude Code's, so Claude's reader reads it)

/// The plug on the command line; shell, writing and the web excluded by name (its headless mode
/// already leaves out the shell and writing), the editor's tools let through without asking.
fn qwen_launch(r: &Request) -> Launch {
    let (prompt, request) = as_argument_or_file(r, briefed(r));
    let mut args: Vec<String> = vec!["-p".into(), prompt];
    args.extend(["-o", "stream-json", "--approval-mode", "default", "--mcp-config"].map(String::from));
    args.push(plug_entry(r).to_string());
    args.extend(
        [
            "--allowed-mcp-server-names",
            "tokigami",
            "--exclude-tools",
            "run_shell_command,write_file,edit,notebook_edit,web_fetch,web_search,monitor",
            "--allowed-tools",
            "mcp__tokigami",
        ]
        .map(String::from),
    );
    if let Some(model) = &r.choice.model {
        args.extend(["-m".to_string(), model.clone()]);
    }
    if let Some(id) = r.resume {
        args.extend(["--resume".to_string(), id.to_string()]);
    }
    Launch { args, files: request.into_iter().collect(), ..Launch::default() }
}

// ---- opencode

/// opencode reads a config of ours (`OPENCODE_CONFIG`, with an empty config folder of ours in place
/// of the user's and no project config): the plug with code mode off (its JavaScript can fetch),
/// then permissions that deny everything and allow reading and the editor's tools. `--standalone`
/// gives it a server of its own, so it reads those and not the shared background one.
fn opencode_launch(r: &Request) -> Launch {
    let mut command = vec![Value::from(r.cli)];
    command.extend(plug_args(r).into_iter().map(Value::from));
    let config = json!({
        "$schema": "https://opencode.ai/config.json",
        "mcp": {"servers": {"tokigami": {
            "type": "local",
            "command": command,
            "environment": {"FILMCRAFT_CONTROL_TOKEN_FILE": "{env:FILMCRAFT_CONTROL_TOKEN_FILE}"},
            "codemode": false,
        }}},
        "permissions": [
            {"action": "*", "resource": "*", "effect": "deny"},
            {"action": "read", "resource": "*", "effect": "allow"},
            {"action": "glob", "resource": "*", "effect": "allow"},
            {"action": "grep", "resource": "*", "effect": "allow"},
            {"action": "tokigami_*", "resource": "*", "effect": "allow"},
        ],
    });
    let file = r.dir.join("opencode").join("tokigami.json");
    let home = r.dir.join("opencode").join("config");
    let mut args: Vec<String> = ["run", "--standalone", "--format", "json"].map(String::from).into();
    if let Some(model) = &r.choice.model {
        args.extend(["-m".to_string(), model.clone()]);
    }
    if let Some(id) = r.resume {
        args.extend(["--session".to_string(), id.to_string()]);
    }
    let (prompt, request) = as_argument_or_file(r, briefed(r));
    args.push(prompt);
    Launch {
        args,
        env: vec![
            ("OPENCODE_CONFIG".into(), file.to_string_lossy().into_owned()),
            ("OPENCODE_CONFIG_DIR".into(), home.to_string_lossy().into_owned()),
            ("OPENCODE_DISABLE_PROJECT_CONFIG".into(), "1".into()),
        ],
        files: vec![
            ("opencode/tokigami.json".into(), config.to_string()),
            ("opencode/config/README".into(), "Tokigami's empty opencode config folder: the user's own is not read.\n".into()),
        ]
        .into_iter()
        .chain(request)
        .collect(),
        stdin: None,
    }
}

/// opencode's `run --format json`: every line names the session; text, tool_use (when the tool is
/// done) and error.
fn read_opencode(line: &str) -> (Vec<Line>, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return (Vec::new(), None) };
    let session = v["sessionID"].as_str().map(str::to_string);
    let part = &v["part"];
    let out = match v["type"].as_str() {
        Some("text") => Some(Line::Agent(part["text"].as_str().unwrap_or_default().trim().to_string())).filter(|l| *l != Line::Agent(String::new())),
        Some("tool_use") => {
            let (tool, editor) = editor_tool(part["tool"].as_str().unwrap_or("tool"));
            Some(Line::Did(describe_call(tool, editor, &part["state"]["input"])))
        }
        Some("error") => {
            let e = &v["error"];
            let why = e["message"].as_str().or_else(|| e["data"]["message"].as_str()).unwrap_or("the agent stopped with an error");
            Some(Line::Problem(why.to_string()))
        }
        _ => None,
    };
    (out.into_iter().collect(), session)
}

// ---- Codex

fn codex_launch(r: &Request) -> Launch {
    // read-only sandbox and no shell tool; the plug given on the command line, so no config
    // file of the user's is touched; the control token passed on to the plug
    let mut args: Vec<String> = ["exec", "--json", "--skip-git-repo-check", "-s", "read-only", "--disable", "shell_tool"].map(String::from).into();
    for setting in [
        format!("mcp_servers.tokigami.command={}", Value::from(r.cli)),
        format!("mcp_servers.tokigami.args={}", json!(plug_args(r))),
        "mcp_servers.tokigami.env_vars=[\"FILMCRAFT_CONTROL_TOKEN_FILE\"]".to_string(),
    ] {
        args.extend(["-c".to_string(), setting]);
    }
    if let Some(model) = &r.choice.model {
        args.extend(["-m".to_string(), model.clone()]);
    }
    // Codex has no extra system prompt flag here: the brief opens the first request
    let text = match r.resume {
        Some(_) => r.prompt.to_string(),
        None => format!("{BRIEF}\n\n{}", r.prompt),
    };
    // Codex has no read tool without its shell, so a long request goes on stdin (`-`)
    let (prompt, stdin) = if text.len() < ARG_LIMIT { (text, None) } else { ("-".to_string(), Some(text)) };
    if let Some(id) = r.resume {
        args.extend(["resume".to_string(), id.to_string()]);
    }
    args.push(prompt);
    Launch { args, stdin, ..Launch::default() }
}

/// Codex's `exec --json` stream: thread.started, item.started and item.completed, turn.failed, error.
fn read_codex(line: &str) -> (Vec<Line>, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return (Vec::new(), None) };
    let text = |v: &Value| v.as_str().unwrap_or_default().trim().to_string();
    let item = &v["item"];
    let out = match (v["type"].as_str(), item["type"].as_str()) {
        (Some("thread.started"), _) => return (Vec::new(), v["thread_id"].as_str().map(str::to_string)),
        (Some("item.completed"), Some("agent_message")) => Some(Line::Agent(text(&item["text"]))).filter(|l| *l != Line::Agent(String::new())),
        (Some("item.started"), Some("mcp_tool_call")) => {
            let tool = item["tool"].as_str().unwrap_or("tool");
            Some(Line::Did(describe_call(tool, item["server"].as_str() == Some("tokigami"), &item["arguments"])))
        }
        (Some("item.started"), Some("command_execution")) => Some(Line::Did(text(&item["command"]))),
        (Some("turn.failed"), _) => Some(Line::Problem(text(&v["error"]["message"]))),
        (Some("error"), _) => Some(Line::Problem(text(&v["message"]))),
        _ => None,
    };
    (out.into_iter().collect(), None)
}

/// The models Codex lists for this account, from the cache it keeps in its home folder.
fn codex_models() -> Vec<String> {
    let home =
        std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".codex")));
    let Some(text) = home.and_then(|h| std::fs::read_to_string(h.join("models_cache.json")).ok()) else { return Vec::new() };
    codex_models_from(&text)
}

/// The listed models in Codex's `models_cache.json`, in its order (hidden ones left out).
pub fn codex_models_from(text: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let list = v.get("models").unwrap_or(&v);
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"].as_str().is_none_or(|vis| vis == "list"))
        .filter_map(|m| m["slug"].as_str().or_else(|| m["id"].as_str()).map(str::to_string))
        .collect()
}

/// One model name a line, blank lines and headings left out: what most `models` commands print.
pub fn models_by_line(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains(' ') && !l.ends_with(':')).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a terminal script as the terminal would, with `typed` as what the user types.
    fn run(script: &str, typed: &str) -> std::process::ExitStatus {
        use std::io::Write;
        let mut child =
            std::process::Command::new("bash").args(["-c", script]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(typed.as_bytes()).unwrap();
        child.wait().unwrap()
    }

    #[test]
    fn an_install_runs_only_after_the_user_presses_enter() {
        let dir = tempfile::tempdir().unwrap();
        let done = dir.path().join("it's done");
        let command = format!("touch {}", sh_quote(&done.to_string_lossy()));
        let script = confirm_script("Installing Test's Agent", &command);
        assert!(!run(&script, "").success());
        assert!(!done.exists(), "ran without Enter");
        assert!(run(&script, "\n").success());
        assert!(done.exists(), "did not run after Enter");
    }

    #[test]
    fn the_terminal_is_the_override_then_omarchys_then_the_desktops() {
        let only = |names: &'static [&'static str]| move |p: &str| names.contains(&p);
        let (t, args) = terminal_from("x", Some("stub".into()), None, only(&["omarchy-launch-floating-terminal-with-presentation"])).unwrap();
        assert_eq!(t, "stub");
        assert!(args.last().is_some_and(|s| s.starts_with("x;")));
        let (t, args) = terminal_from("x", None, None, only(&["omarchy-launch-floating-terminal-with-presentation", "xdg-terminal-exec"])).unwrap();
        assert_eq!((t.as_str(), args), ("omarchy-launch-floating-terminal-with-presentation", vec!["x".to_string()]));
        assert_eq!(terminal_from("x", None, Some("wezterm".into()), only(&["wezterm", "foot"])).unwrap().0, "wezterm");
        assert!(terminal_from("x", None, None, only(&[])).is_none());
    }

    #[test]
    fn an_omarchy_account_dispatcher_is_not_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let accounts = dir.path().join("omarchy/agent-accounts/bin");
        std::fs::create_dir_all(&accounts).unwrap();
        std::fs::write(accounts.join("claude"), "").unwrap();
        let path = std::env::join_paths([&accounts]).unwrap();
        assert!(!on_path_in(&path, "claude"));
        std::fs::write(dir.path().join("claude"), "").unwrap();
        let path = std::env::join_paths([&accounts, &dir.path().to_path_buf()]).unwrap();
        assert!(on_path_in(&path, "claude"));
    }

    #[test]
    fn every_agent_has_a_unique_key_and_a_way_to_install() {
        for (i, a) in AGENTS.iter().enumerate() {
            assert!(!a.install.is_empty(), "{} has no install", a.key);
            assert!(AGENTS[..i].iter().all(|b| b.key != a.key), "{} twice", a.key);
        }
    }

    /// Start's show-how card reads the engine's table: every agent this panel can start has its
    /// line there, under the same key, name and program, in the same order.
    #[test]
    fn hyprcut_agents_panel_and_the_engine_table_know_the_same_agents() {
        let panel: Vec<_> = AGENTS.iter().map(|a| (a.key, a.label)).collect();
        let engine: Vec<_> = filmcraft_engine::hyprcut_agents::KNOWN.iter().map(|(k, l, _)| (*k, *l)).collect();
        assert_eq!(panel, engine);
        for a in AGENTS {
            assert_eq!(a.program, a.key, "the card starts {} by its key", a.label);
            assert!(filmcraft_engine::hyprcut_agents::mcp_line(a.key, "tokigami", "tokigami-cli").is_some_and(|l| l.contains("tokigami-cli mcp")), "{}", a.key);
        }
    }
}

#[cfg(test)]
mod agent_tests {
    use super::super::{Choice, Line, Request, take};
    use super::*;

    fn request<'a>(choice: &'a Choice, resume: Option<&'a str>) -> Request<'a> {
        Request {
            choice,
            program: choice.agent.program,
            cli: "/bin/filmcraft-cli",
            plug: &Plug::Bridge(9886),
            prompt: "cut here",
            resume,
            dir: Path::new("/w"),
        }
    }

    fn choice(key: &str) -> Choice {
        Choice { agent: find(key).unwrap(), model: Some("m1".into()) }
    }

    /// The plug carries the editor's name in every agent's config (arguments, environment and the
    /// files written for it), the same name the show-how card gives, and never the old one.
    #[test]
    fn every_agent_names_the_plug_tokigami() {
        let name = filmcraft_engine::hyprcut_workflow::MCP_NAME;
        for a in AGENTS {
            let c = Choice { agent: a, model: None };
            let l = (a.launch)(&request(&c, None));
            let all = [l.args.join("\n"), format!("{:?}", l.env), format!("{:?}", l.files)].join("\n");
            assert!(all.contains(name), "{}: no {name} plug", a.key);
            // command ids (`hyprcut.fixSound`) keep the inside name; nothing else may
            assert!(!all.replace("hyprcut.", "").contains("hyprcut"), "{}: the old plug name", a.key);
        }
    }

    #[test]
    fn gemini_lets_in_only_the_plug_and_reading_and_denies_the_shell_twice() {
        let c = choice("gemini");
        let l = (c.agent.launch)(&request(&c, None));
        let at = |flag: &str| l.args.iter().position(|a| a == flag).map(|i| l.args[i + 1].clone());
        assert_eq!(at("-o").as_deref(), Some("stream-json"));
        assert_eq!(at("--allowed-mcp-server-names").as_deref(), Some("tokigami"));
        assert_eq!(at("-m").as_deref(), Some("m1"));
        assert!(at("-p").is_some_and(|p| p.starts_with("You are the agent inside Tokigami") && p.ends_with("cut here")));
        assert!(!l.args.iter().any(|a| a == "yolo" || a == "--yolo"));
        let settings: Value = serde_json::from_str(&l.files.iter().find(|f| f.0.ends_with("settings.json")).unwrap().1).unwrap();
        let core: Vec<&str> = settings["tools"]["core"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(!core.iter().any(|t| ["run_shell_command", "write_file", "replace", "web_fetch"].contains(t)));
        assert!(settings["mcpServers"]["tokigami"]["env"]["FILMCRAFT_CONTROL_TOKEN_FILE"].is_string());
        assert!(settings["mcpServers"]["tokigami"]["env"].get("FILMCRAFT_CONTROL_TOKEN").is_none(), "the file, never the token");
        let policy = &l.files.iter().find(|f| f.0.ends_with("policy.toml")).unwrap().1;
        assert!(policy.contains("run_shell_command") && policy.contains("\"deny\""));
        assert!(at("--admin-policy").is_some_and(|p| p.ends_with("policy.toml")));
        assert!(l.env.iter().any(|(k, v)| k == "GEMINI_CLI_SYSTEM_SETTINGS_PATH" && v.ends_with("settings.json")));
        let resumed = (c.agent.launch)(&request(&c, Some("s1")));
        assert!(resumed.args.windows(2).any(|w| w == ["-r", "s1"]));
        assert!(resumed.args.iter().any(|a| a == "cut here"));
    }

    #[test]
    fn gemini_streams_its_answer_in_pieces_that_join_into_one_line() {
        let c = choice("gemini");
        assert_eq!((c.agent.read)(r#"{"type":"init","session_id":"g1","model":"x"}"#).1.as_deref(), Some("g1"));
        let mut log = vec![Line::You("cut".into())];
        for l in [
            r#"{"type":"message","role":"user","content":"cut"}"#,
            r#"{"type":"tool_use","tool_name":"mcp_tokigami_command_run","tool_id":"t","parameters":{"id":"clip.audioGain","params":{"db":-6}}}"#,
            r#"{"type":"message","role":"assistant","content":"Lowered ","delta":true}"#,
            r#"{"type":"message","role":"assistant","content":"two clips.","delta":true}"#,
            r#"{"type":"tool_use","tool_name":"read_file","tool_id":"t2","parameters":{"id":"x"}}"#,
            r#"{"type":"result","status":"error","error":{"message":"quota"}}"#,
        ] {
            take(&mut log, (c.agent.read)(l).0);
        }
        assert_eq!(
            log[1..],
            [
                Line::Did(r#"clip.audioGain {"db":-6}"#.into()),
                Line::Agent("Lowered two clips.".into()),
                Line::Did(r#"read_file {"id":"x"}"#.into()),
                Line::Problem("quota".into())
            ]
        );
    }

    #[test]
    fn qwen_gets_the_plug_and_no_shell_or_writing() {
        let c = choice("qwen");
        let l = (c.agent.launch)(&request(&c, Some("q1")));
        let at = |flag: &str| l.args.iter().position(|a| a == flag).map(|i| l.args[i + 1].clone());
        assert_eq!(at("-o").as_deref(), Some("stream-json"));
        assert!(at("--mcp-config").is_some_and(|c| c.contains("127.0.0.1:9886") && c.contains("FILMCRAFT_CONTROL_TOKEN_FILE")));
        let excluded = at("--exclude-tools").unwrap();
        assert!(["run_shell_command", "write_file", "edit", "web_fetch"].iter().all(|t| excluded.split(',').any(|e| e == *t)));
        assert_eq!(at("--allowed-tools").as_deref(), Some("mcp__tokigami"));
        assert_eq!(at("--resume").as_deref(), Some("q1"));
        assert_ne!(at("--approval-mode").as_deref(), Some("yolo"));
    }

    #[test]
    fn opencode_denies_everything_then_allows_reading_and_the_editor() {
        let c = choice("opencode");
        let l = (c.agent.launch)(&request(&c, None));
        assert_eq!(l.args[..2], ["run", "--standalone"]);
        assert!(!l.args.iter().any(|a| a == "--auto"));
        let config: Value = serde_json::from_str(&l.files.iter().find(|f| f.0.ends_with("tokigami.json")).unwrap().1).unwrap();
        let rules = config["permissions"].as_array().unwrap();
        assert_eq!(rules[0], json!({"action": "*", "resource": "*", "effect": "deny"}));
        assert!(rules[1..].iter().all(|r| r["effect"] == "allow" && ["read", "glob", "grep", "tokigami_*"].contains(&r["action"].as_str().unwrap())));
        assert_eq!(config["mcp"]["servers"]["tokigami"]["codemode"], false);
        let env = |k: &str| l.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert!(env("OPENCODE_CONFIG").is_some_and(|f| f.ends_with("tokigami.json")));
        assert!(env("OPENCODE_CONFIG_DIR").is_some_and(|d| d.starts_with("/w")));
        let (lines, id) = (c.agent.read)(
            r#"{"type":"tool_use","sessionID":"o1","part":{"tool":"tokigami_command_run","state":{"status":"completed","input":{"id":"markers.add"}}}}"#,
        );
        assert_eq!((lines, id.as_deref()), (vec![Line::Did("markers.add".into())], Some("o1")));
        assert_eq!(models_by_line("anthropic/claude-x\nopenai/gpt-y\n\n"), ["anthropic/claude-x", "openai/gpt-y"]);
    }
}
