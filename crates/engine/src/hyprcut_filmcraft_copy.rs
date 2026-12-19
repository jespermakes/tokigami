// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: Save a FilmCraft Copy (Jesper Makes fork, AF-9, `docs/hyprcut/af9-lean-2026-12-18.md`).
//!
//! A lean `.tokigami` carries our own header, which FilmCraft's reader refuses. This command writes
//! the open film as a stock `.fcproj` beside it (or where `path` says): the stock encoder's compact
//! line, the view inside, media paths relative to the copy, exactly what a FilmCraft build writes and
//! opens. It is a copy: the open film keeps its own file and stays as clean or unsaved as it was.
//!
//! Without `path` the copy is `<film> (FilmCraft).fcproj` beside the film, and an existing file of
//! that name is kept unless `replace` is true, so no older `.fcproj` of his is ever overwritten by a
//! call that did not name it.

use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

/// The command id.
pub const ID: &str = "hyprcut.file.saveFilmCraftCopy";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: ID,
        label: "Save a FilmCraft Copy…",
        menu: &["File"],
        shortcut: None,
        params: r#"{"path":str?,"replace":bool?}  (a .fcproj; beside the film as "<film> (FilmCraft).fcproj" when left out)"#,
        enabled: |_| if crate::hyprcut_export::on() { Ok(()) } else { Err("Tokigami only".into()) },
        run: save_copy,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

/// Where the copy goes when no path is given: `<film> (FilmCraft).fcproj` beside the film.
pub fn default_path(film: &str) -> String {
    let (stem, _) = crate::hyprcut_format::split(film);
    format!("{stem} (FilmCraft).{}", crate::hyprcut_format::STOCK_EXT)
}

fn save_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let named = p.get("path").and_then(Value::as_str).map(str::to_string);
    let path = match &named {
        Some(path) => path.clone(),
        None => default_path(s.path.as_deref().ok_or_else(|| EngineError::BadParams { cmd: ID.into(), msg: "the film was never saved: give `path`".into() })?),
    };
    let is_fcproj = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(crate::hyprcut_format::STOCK_EXT));
    if !is_fcproj {
        return Err(EngineError::BadParams { cmd: ID.into(), msg: format!("{path}: a FilmCraft copy is a .fcproj") });
    }
    if s.path.as_deref() == Some(path.as_str()) {
        return Err(EngineError::BadParams { cmd: ID.into(), msg: format!("{path} is the film itself: Save writes it") });
    }
    let replace = p.get("replace").and_then(Value::as_bool).unwrap_or(false);
    let keep = named.is_none() && !replace;
    // on the save worker the worker asks whether a file is there; only the stock path asks here
    if keep && !crate::hyprcut_save::takes(s, &path) && s.services.file_size(&path).is_ok() {
        return Err(EngineError::Other(format!("{path}: {}", crate::hyprcut_save::EXISTS)));
    }
    let mut r = crate::hyprcut_save::keeping(keep, || crate::commands::write_project(s, Some(&path), false))?;
    r["filmcraft"] = json!(true);
    Ok(r)
}
