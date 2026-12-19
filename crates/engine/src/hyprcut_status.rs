// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: how the editor stands, in one small answer (Jesper Makes fork, 16 Dec 2026).
//!
//! For the Tokigami plugin in the Omarchy bar (`tools/omarchy-plugin/jespermakes.tokigami`), which
//! asks every few seconds: which film is open and whether it is saved, the sequence and its length,
//! and the newest export with how far it is. `project.inspect` answers the film too, but with the
//! whole bin tree (hundreds of rows on a long film), and `hyprcut.exportDetails` opens a window;
//! this one is small and changes nothing.
//!
//! `hyprcut.status` is read only and from memory only (no drive is asked). One hook: `commands.rs`
//! adds [`commands`] to the list.

use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always};
use crate::{Job, JobKind, Result, Session};

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "hyprcut.status",
        label: "Editor Status",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: always,
        run: status,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

fn status(s: &mut Session, _: &Value) -> Result<Value> {
    let name = s.state.active_sequence.and_then(|id| s.project.item(id)).map(|i| i.name.clone());
    let sequence = s.active_sequence().map(|q| json!({"name": name, "seconds": q.duration().0 as f64 / 254_016_000_000.0}));
    let export = s.jobs.iter().rev().find(|j| matches!(j.kind, JobKind::Export | JobKind::QuickExport | JobKind::Queue)).map(export);
    Ok(json!({
        "film": {"name": s.project.name, "path": s.path, "saved": !s.is_dirty()},
        "sequence": sequence,
        "export": export,
    }))
}

/// The newest export: where it writes, how far it is, and how it ended.
fn export(j: &Job) -> Value {
    let result = j.result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let started = crate::hyprcut_export::started(&j.progress);
    let cancelled = j.progress.cancel.load(Ordering::Relaxed);
    let (state, error) = match &result {
        None => ("running", None),
        Some(Ok(_)) => ("done", None),
        Some(Err(_)) if cancelled => ("cancelled", None),
        Some(Err(e)) => ("failed", Some(e.clone())),
    };
    json!({
        "job": j.id,
        "label": j.label,
        "state": state,
        "progress": j.progress.fraction(),
        "etaSeconds": j.progress.eta().map(|d| d.as_secs_f64()),
        "path": started.as_ref().map(|s| s.path.clone()),
        "format": started.as_ref().map(|s| s.format.clone()),
        "error": error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_export_says_how_it_ended_and_a_cancel_is_not_a_failure() {
        let mut s = Session::default();
        let failed = Job::new(1, "a".into(), JobKind::Export);
        *failed.result.lock().unwrap() = Some(Err("disk full".into()));
        let cancelled = Job::new(2, "b".into(), JobKind::Export);
        cancelled.progress.cancel.store(true, Ordering::Relaxed);
        *cancelled.result.lock().unwrap() = Some(Err("cancelled".into()));
        s.jobs.push(failed.clone());
        assert_eq!(s.execute("hyprcut.status", json!({})).unwrap()["export"]["state"], "failed");
        s.jobs.push(cancelled);
        let out = s.execute("hyprcut.status", json!({})).unwrap();
        assert_eq!(out["export"]["state"], "cancelled", "the newest export is the one shown");
        assert!(out["export"]["error"].is_null());
    }

    #[test]
    fn a_preview_render_is_not_an_export() {
        let mut s = Session::default();
        s.jobs.push(Job::new(1, "preview".into(), JobKind::Preview));
        assert!(s.execute("hyprcut.status", json!({})).unwrap()["export"].is_null());
    }
}
