// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the answer of work the window does on a worker (Jesper Makes fork, SP-06, AG-05,
//! 19 Dec 2026).
//!
//! In the open window an import from another editor, an export for another editor, Bring Online
//! and Fix Sound or Fix Colours called without measurements run on a worker, so the window never
//! waits on a drive (HYPRCUT.md rule 7). The call answers at once with `"job"`; this is where an
//! agent or `hc` learns how it went:
//!
//! | command | changes | what it does |
//! |---|---|---|
//! | `hyprcut.job.result {"job"}` | no | `{"job", "kind", "done": false}` while it runs; then `{"done": true, "result"}` or `{"done": true, "error"}` |
//!
//! The answer in `result` is the one the command gives when it runs in place. Finished jobs are
//! kept for the last [`KEEP`]. A headless session or the CLI runs these commands in place and
//! never answers with a job.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad};
use crate::{Result, Session};

pub const RESULT: &str = "hyprcut.job.result";
/// How many finished jobs are kept for `result`.
const KEEP: usize = 32;

enum State {
    Running,
    Done(std::result::Result<Value, String>),
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static JOBS: Mutex<BTreeMap<u64, (&'static str, State)>> = Mutex::new(BTreeMap::new());

/// A job of `kind` (the command id) has started on a worker: its id, for the call's answer.
pub fn start(kind: &'static str) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).insert(id, (kind, State::Running));
    id
}

/// Job `id` is done with `answer`. The oldest finished jobs past [`KEEP`] are forgotten.
pub fn finish(id: u64, answer: std::result::Result<Value, String>) {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(job) = jobs.get_mut(&id) {
        job.1 = State::Done(answer);
    }
    let done: Vec<u64> = jobs.iter().filter(|(_, (_, s))| matches!(s, State::Done(_))).map(|(id, _)| *id).collect();
    for old in done.iter().take(done.len().saturating_sub(KEEP)) {
        jobs.remove(old);
    }
}

/// Whether job `id` still runs.
pub fn running(id: u64) -> bool {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).get(&id).is_some_and(|(_, s)| matches!(s, State::Running))
}

fn result(_: &mut Session, p: &Value) -> Result<Value> {
    let id = p.get("job").and_then(Value::as_u64).ok_or_else(|| bad(RESULT, "need `job` (the id the call answered with)"))?;
    let jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let (kind, state) = jobs.get(&id).ok_or_else(|| bad(RESULT, format!("no job {id}: it never ran in this window, or is long finished")))?;
    Ok(match state {
        State::Running => json!({"job": id, "kind": kind, "done": false}),
        State::Done(Ok(v)) => json!({"job": id, "kind": kind, "done": true, "result": v}),
        State::Done(Err(e)) => json!({"job": id, "kind": kind, "done": true, "error": e}),
    })
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: RESULT,
        label: "Background Job Result",
        menu: &[],
        shortcut: None,
        params: r#"{"job":id}  (the id a call answered with when it ran on a worker)"#,
        enabled: always,
        run: result,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_says_it_runs_then_gives_its_answer_or_its_error() {
        let mut s = Session::default();
        let (ok, bad_job) = (start("hyprcut.interchange.export"), start("hyprcut.media.bringOnline"));
        assert_eq!(s.execute(RESULT, json!({"job": ok})).unwrap()["done"], false);
        finish(ok, Ok(json!({"path": "/tmp/x.aaf"})));
        finish(bad_job, Err("the drive is gone".into()));
        let r = s.execute(RESULT, json!({"job": ok})).unwrap();
        assert_eq!((r["done"].clone(), r["result"]["path"].clone()), (json!(true), json!("/tmp/x.aaf")));
        assert_eq!(s.execute(RESULT, json!({"job": bad_job})).unwrap()["error"], "the drive is gone");
        assert!(s.execute(RESULT, json!({"job": 0})).is_err(), "an unknown job is an error, not a running one");
    }
}
