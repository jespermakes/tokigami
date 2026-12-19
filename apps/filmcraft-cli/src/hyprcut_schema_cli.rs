// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hyprcut fork: `tokigami-cli validate FILM` and `tokigami-cli schema [FILM ...]`.
//!
//! Both only read. `validate` says whether the editor opens a film and, when not, the JSON Pointer
//! of the value that stops it; `schema` prints the film's JSON Schema, made from this build's types
//! (`filmcraft_format::hyprcut_schema`).

use crate::args::Args;
use filmcraft_format::hyprcut_schema::{self, Problem, Report};
use serde_json::json;

const HELP: &str = "
FILMS
  validate <film> [--json]      say whether the editor opens a film; if not, what is wrong and
                                where (a JSON Pointer into the film); keys no field reads are
                                warnings; exit 1 when it does not open
  schema [--out p]              the film file's JSON Schema, made from this build's types
";

/// The help for these subcommands, in our build only (stock has none of them).
pub(crate) fn help() -> &'static str {
    if filmcraft_time::hyprcut_app::ours() { HELP } else { "" }
}

pub(crate) async fn run(a: &Args, cmd: &str) {
    match cmd {
        "validate" => validate(a).await,
        _ => schema(a).await,
    }
}

async fn validate(a: &Args) {
    let path = a.pos(1).unwrap_or_else(|| crate::usage("validate <film> [--json]"));
    let bytes = crate::read_file(path).await.unwrap_or_else(|e| crate::fail(format!("{path}: {e}")));
    let report = hyprcut_schema::validate(&bytes);
    if a.flag("--json") {
        crate::print(a, &report.to_json());
    } else {
        outln!("{}", text(path, &report));
    }
    if !report.ok() {
        std::process::exit(1);
    }
}

/// The report as lines a person or an agent reads.
fn text(path: &str, r: &Report) -> String {
    let mut out = Vec::new();
    let version = r.schema_version.map(|v| format!("schema v{v}")).unwrap_or_else(|| "no schema version".into());
    let upgrade = match (r.upgraded_from, r.errors.is_empty() && r.warnings.is_empty()) {
        (Some(_), true) => format!("; the editor upgrades it to v{} on open", filmcraft_format::SCHEMA_VERSION),
        (Some(_), false) => {
            format!("; the editor upgrades it to v{} on open, and the paths below are into the upgraded film", filmcraft_format::SCHEMA_VERSION)
        }
        (None, _) => String::new(),
    };
    if r.ok() {
        out.push(format!("{path}: opens ({version}{upgrade})"));
    } else {
        out.push(format!("{path}: does not open ({version}{upgrade})"));
    }
    let line = |kind: &str, p: &Problem| {
        let at = if p.path.is_empty() { "the file".to_string() } else { p.path.clone() };
        format!("  {kind} at {at}: {}", p.message)
    };
    out.extend(r.errors.iter().map(|p| line("error", p)));
    out.extend(r.warnings.iter().map(|p| line("warning", p)));
    if r.more_warnings > 0 {
        out.push(format!("  and {} more warnings", r.more_warnings));
    }
    out.join("\n")
}

async fn schema(a: &Args) {
    let (schema, stats) = hyprcut_schema::film_schema().unwrap_or_else(|e| crate::fail(e));
    let text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    match a.opt("--out") {
        Some(out) => {
            std::fs::write(out, format!("{text}\n")).unwrap_or_else(|e| crate::fail(format!("{out}: {e}")));
            let types = schema["$defs"].as_object().map_or(0, |d| d.len());
            crate::print(a, &json!({"path": out, "types": types, "runs": stats.runs, "bytes": text.len() + 1}));
        }
        None => outln!("{text}"),
    }
}
