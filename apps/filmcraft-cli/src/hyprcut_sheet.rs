//! `sheet`: the cut sheet of a film, applying an edited one, and edits by line anchor (Jesper Makes
//! fork, AF-2 and AF-8).
//!
//! The work is the engine's `hyprcut.sheet`, `hyprcut.sheet.apply` and `hyprcut.sheet.edit`; this
//! is the shell side. The film is opened as `--project` would open it, so the save lock and
//! `--bridge` work as for `exec`. An apply or edit that changed something saves the film back to
//! its own path with a plain save (or to `--save-as`); a dry run, a refused edit or an unchanged
//! sheet writes nothing.

use serde_json::{Value, json};

use crate::args::Args;
use crate::{Backend, fail, print, project_lock, read_text, usage};

const USAGE: &str = "sheet <film> [--timecode timeline|all|none] [--json] | sheet <film> --apply <edited | -> [--dry-run] [--force] [--save-as p] | sheet <film> --edit '<anchor> <key> <value>...' [--edit ...] | --edit - [--dry-run] [--save-as p]";

const EDIT_USAGE: &str = "sheet-edit <film> '<anchor> <key> <value>...' ['<edit>'...] | sheet-edit <film> - [--dry-run] [--save-as p]";

/// The arguments again, with the film as `--project` and, for an apply that may save, `--save`.
fn with_film(a: &Args, film: Option<&str>, save: bool) -> Args {
    let mut raw: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if let Some(f) = film
        && a.opt("--project").is_none()
    {
        raw.push("--project".into());
        raw.push(f.into());
    }
    if save && a.opt("--save-as").is_none() && !a.flag("--save") {
        raw.push("--save".into());
    }
    Args::parse(raw)
}

pub(crate) async fn run(a: &Args) {
    let film = a.pos(1);
    // `sheet-edit FILM EDIT...`: the edits are the words after the film (`-` reads stdin)
    let edit_cmd = a.pos(0) == Some("sheet-edit");
    if edit_cmd && a.pos(2).is_none() && a.opts("--edit").is_empty() {
        usage(EDIT_USAGE);
    }
    if !edit_cmd && a.pos(2).is_some() {
        usage(USAGE);
    }
    let bridge = a.opt("--bridge").is_some();
    if film.is_none() && a.opt("--project").is_none() && !bridge && !a.flag("--demo") {
        usage(USAGE);
    }
    let mut edits = a.opts("--edit");
    if edit_cmd {
        edits.extend(a.positionals.iter().skip(2).map(String::as_str));
    }
    let dry = a.flag("--dry-run");
    let (cmd, params) = if !edits.is_empty() {
        if a.opt("--apply").is_some() {
            usage(USAGE);
        }
        let mut lines = Vec::new();
        for e in edits {
            if e == "-" {
                lines.push(std::io::read_to_string(std::io::stdin()).unwrap_or_else(|e| fail(e)));
            } else {
                lines.push(e.to_string());
            }
        }
        ("hyprcut.sheet.edit", json!({"edits": lines.join("\n"), "dryRun": dry}))
    } else if let Some(edited) = a.opt("--apply") {
        let text = if edited == "-" {
            std::io::read_to_string(std::io::stdin()).unwrap_or_else(|e| fail(e))
        } else {
            read_text(edited).await.unwrap_or_else(|e| fail(format!("{edited}: {e}")))
        };
        ("hyprcut.sheet.apply", json!({"sheet": text, "dryRun": dry, "force": a.flag("--force")}))
    } else {
        let b2 = with_film(a, film, false);
        let mut b = Backend::open(&b2);
        let mut params = json!({});
        if let Some(tc) = a.opt("--timecode") {
            params["timecode"] = json!(tc);
        }
        match b.exec("hyprcut.sheet", params).await {
            Ok(v) if a.flag("--json") => print(a, &v),
            Ok(v) => out!("{}", v["sheet"].as_str().unwrap_or_default()),
            Err(e) => fail(format!("hyprcut.sheet: {e}")),
        }
        return;
    };
    let saves = !dry && !bridge && (film.is_some() || a.opt("--project").is_some() || a.opt("--save-as").is_some());
    let a2 = with_film(a, film, saves);
    let _lock = project_lock::for_save(&a2);
    let mut b = Backend::open(&a2);
    let v: Value = b.exec(cmd, params).await.unwrap_or_else(|e| fail(format!("{cmd}: {e}")));
    print(a, &v);
    if saves && v["applied"].as_u64().unwrap_or(0) > 0 {
        b.finish(&a2).await;
    }
}
