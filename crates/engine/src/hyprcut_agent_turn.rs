//! Tokigami: one agent turn is one undo step (Jesper Makes fork, AG-01 and AG-04, 19 Dec 2026).
//!
//! An agent request ran as dozens of commands over the control door, each its own undo step:
//! "dissolve every cut" was 76 Ctrl+Z. Now the agent panel opens a turn before it starts the agent
//! (`hyprcut.agent.begin {"label"}`) and closes it when the agent ends (`hyprcut.agent.end
//! {"cancel"?}`). Every edit made over the door in between folds into one step named after the
//! request; the history keeps only the film from before the turn, not one copy per edit. Cancel
//! takes the whole turn back.
//!
//! His own work wins. The first edit, undo or redo that does not come over the door (he dragged a
//! clip, pressed Ctrl+Z) ends the turn's step first, so his edit is its own step and Cancel no
//! longer takes anything back. The agent's later edits are then ordinary steps.
//!
//! A turn belongs to the film it started on (AG-04). When another film is opened, the turn is
//! over: every door call is refused until the panel closes the turn, so an agent never carries on
//! into a different film.
//!
//! A turn can end as a proposal instead (AG-06): `hyprcut.agent.end {"preview":true}` keeps the
//! turn's result aside and puts the film back as it was before the turn, byte for byte, clean
//! included. The timeline draws the proposal as ghosts (`hyprcut_ghost`). `hyprcut.agent.accept`
//! (Alt+A) lands it as the turn's one undo step; `hyprcut.agent.reject` (Alt+R) drops
//! it and the film is untouched. A proposal is only for the film it was made on: once the film
//! changed in any way (his edit, an undo, a background job writing into it, another film opened),
//! accept refuses and the proposal waits to be rejected.
//!
//! The door flag ([`Session::hyprcut_door`]) is set by the window around each control request
//! (`app/control.rs`, one line); a session without a window never sets it, so the CLI and tests
//! see ordinary steps unless they set it.

use serde_json::{Value, json};

use std::sync::Arc;

use filmcraft_project::Project;

use crate::commands::{CommandSpec, NamedKeys, always, bool_p, str_p};
use crate::{Checkpoint, EditorState, EngineError, Result, Session, hyprcut_ghost};

pub const BEGIN: &str = "hyprcut.agent.begin";
pub const END: &str = "hyprcut.agent.end";
/// Land the waiting proposal as one undo step (AG-06).
pub const ACCEPT: &str = "hyprcut.agent.accept";
/// Drop the waiting proposal; the film stays as it is (AG-06).
pub const REJECT: &str = "hyprcut.agent.reject";
/// What the waiting proposal would do, clip by clip (AG-06).
pub const PREVIEW: &str = "hyprcut.agent.preview";

/// An agent turn that the panel has not closed yet.
pub(crate) struct Turn {
    label: String,
    /// The film it started on.
    epoch: u64,
    state: State,
}

enum State {
    /// Its edits fold into one step at `undo_at`; `before` is the film from before the turn.
    Open { before: Box<Checkpoint>, undo_at: usize, limit: usize },
    /// He made an edit of his own: the turn's step ended there.
    Closed,
    /// Another film was opened: door calls are refused.
    FilmChanged,
    /// The turn ended as a proposal (AG-06): `after` is the film it made, `base` the film it was
    /// made against (the film now, unless something changed it since).
    Preview { after: Box<(Arc<Project>, EditorState)>, base: Arc<Project> },
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: always,
        run,
        // not journaled: a begin or end is no edit, and must not end the turn as his own edit does
        journal: false,
        named: NamedKeys::NONE,
    };
    let keyed = |id, label, key, params, run, journal| CommandSpec { shortcut: Some(key), journal, ..spec(id, label, params, run) };
    vec![
        spec(
            BEGIN,
            "Begin Agent Turn",
            r#"{"label":string}  (every edit an agent makes through its connection until hyprcut.agent.end is one undo step)"#,
            begin,
        ),
        spec(
            END,
            "End Agent Turn",
            r#"{"cancel":bool?, "preview":bool?}  (cancel takes the turn back, unless the user edited during it; preview keeps it aside as a proposal to accept or reject)"#,
            end,
        ),
        // accept is an edit, so the journal has it; reject and the read change nothing
        keyed(ACCEPT, "Accept Agent Proposal", "Alt+A", "{}  (the waiting proposal lands as one undo step)", accept, true),
        keyed(REJECT, "Reject Agent Proposal", "Alt+R", "{}  (the waiting proposal is dropped; the film stays as it is)", reject, false),
        spec(PREVIEW, "Agent Proposal", "{}  (what the waiting proposal would do to each clip of the open sequence)", preview),
    ]
}

fn begin(s: &mut Session, p: &Value) -> Result<Value> {
    if waiting(s).is_some() {
        return Err(EngineError::Other("an agent proposal is waiting: accept it (Alt+A) or reject it (Alt+R) first".into()));
    }
    if s.agent_turn.is_some() {
        finish(s);
    }
    let label = str_p(p, "label").map(str::trim).filter(|l| !l.is_empty()).unwrap_or("Agent");
    let label: String = label.chars().take(60).collect();
    let undo_at = s.history.undo.len();
    let limit = s.history.limit;
    // every step the turn makes stays where it is while the turn runs
    s.history.limit = usize::MAX;
    s.history.one_step_from = Some(undo_at);
    s.history.merge_key = None;
    s.agent_turn =
        Some(Turn { label: format!("Agent: {label}"), epoch: s.document_epoch, state: State::Open { before: Box::new(s.checkpoint()), undo_at, limit } });
    Ok(json!({"label": label}))
}

fn end(s: &mut Session, p: &Value) -> Result<Value> {
    let cancel = bool_p(p, "cancel").unwrap_or(false);
    let preview_asked = bool_p(p, "preview").unwrap_or(false);
    let Some(mut turn) = s.agent_turn.take() else { return Ok(json!({"open": false, "rolledBack": false})) };
    match turn.state {
        State::Open { before, undo_at, limit } => {
            let steps = s.history.undo.len().saturating_sub(undo_at);
            if cancel && steps > 0 {
                s.history.one_step_from = None;
                s.history.limit = limit;
                s.roll_back(*before);
                return Ok(json!({"open": true, "rolledBack": true, "steps": 0}));
            }
            if preview_asked && steps > 0 && !Arc::ptr_eq(&s.project, &before.project) {
                // AG-06: the result goes aside, the film goes back to before the turn
                let after = Box::new((Arc::clone(&s.project), s.state.clone()));
                s.history.one_step_from = None;
                s.history.limit = limit;
                s.roll_back(*before);
                turn.state = State::Preview { after, base: Arc::clone(&s.project) };
                s.agent_turn = Some(turn);
                let mut r = preview(s, &Value::Null)?;
                r["open"] = json!(true);
                r["preview"] = json!(true);
                r["steps"] = json!(steps);
                return Ok(r);
            }
            restore(s, undo_at, limit, &turn.label);
            Ok(json!({"open": true, "rolledBack": false, "steps": steps}))
        }
        State::Closed => Ok(json!({"open": true, "rolledBack": false, "editedDuringTurn": true})),
        State::FilmChanged => Ok(json!({"open": true, "rolledBack": false, "filmChanged": true})),
        // a proposal already waits; ending again changes nothing
        State::Preview { .. } => {
            s.agent_turn = Some(turn);
            Ok(json!({"open": true, "rolledBack": false, "previewWaiting": true}))
        }
    }
}

/// The waiting proposal: its label, the film it made and the film it was made against.
fn waiting(s: &Session) -> Option<(&str, &(Arc<Project>, EditorState), &Arc<Project>)> {
    let turn = s.agent_turn.as_ref()?;
    match &turn.state {
        State::Preview { after, base } => Some((turn.label.as_str(), after.as_ref(), base)),
        _ => None,
    }
}

/// Why the waiting proposal can no longer land on the film as it is now; None while it can.
fn stale(s: &Session) -> Option<&'static str> {
    let turn = s.agent_turn.as_ref()?;
    let State::Preview { base, .. } = &turn.state else { return None };
    if turn.epoch != s.document_epoch {
        Some("another film was opened since the proposal was made")
    } else if !Arc::ptr_eq(base, &s.project) {
        Some("the film changed since the proposal was made")
    } else {
        None
    }
}

/// What the waiting proposal would land, for the timeline's ghosts: its label, the film it made,
/// and whether it can still land. None when no proposal waits.
pub fn proposal(s: &Session) -> Option<Proposal<'_>> {
    let (label, after, _) = waiting(s)?;
    Some(Proposal { label, after: &after.0, stale: stale(s) })
}

/// A waiting agent proposal ([`proposal`]).
pub struct Proposal<'a> {
    /// "Agent: <request>", the name its undo step gets.
    pub label: &'a str,
    /// The film it would land.
    pub after: &'a Arc<Project>,
    /// Why it can no longer land, when it cannot.
    pub stale: Option<&'static str>,
}

fn accept(s: &mut Session, _: &Value) -> Result<Value> {
    if waiting(s).is_none() {
        return Err(EngineError::Other(format!("`{ACCEPT}`: no agent proposal is waiting")));
    }
    if let Some(why) = stale(s) {
        return Err(EngineError::Other(format!("`{ACCEPT}` refused: {why}; reject it (Alt+R) and ask the agent again")));
    }
    let Some(Turn { label, state: State::Preview { after, .. }, .. }) = s.agent_turn.take() else {
        return Err(EngineError::Other(format!("`{ACCEPT}`: no agent proposal is waiting")));
    };
    let (project, after_state) = *after;
    s.edit(&label, |p, st| {
        *p = (*project).clone();
        keep_his_view(st, &after_state, p);
        Ok(())
    })?;
    Ok(json!({"accepted": true, "label": label}))
}

/// The editor state after accepting: his own view (playheads, zoom, clipboard, what is open) as
/// it is now, with sequences the agent opened added, and his selection without clips that left.
fn keep_his_view(st: &mut EditorState, agent: &EditorState, p: &Project) {
    for id in &agent.open_sequences {
        if !st.open_sequences.contains(id) && p.sequence(*id).is_some() {
            st.open_sequences.push(*id);
        }
    }
    if let Some(seq) = st.active_sequence.and_then(|id| p.sequence(id)) {
        st.selection.retain(|c| seq.find_item(*c).is_some());
    }
}

fn reject(s: &mut Session, _: &Value) -> Result<Value> {
    if waiting(s).is_none() {
        return Ok(json!({"rejected": false, "note": "no agent proposal is waiting"}));
    }
    let why = stale(s);
    s.agent_turn = None;
    Ok(json!({"rejected": true, "stale": why}))
}

fn preview(s: &mut Session, _: &Value) -> Result<Value> {
    let Some((label, after, base)) = waiting(s) else { return Ok(json!({"waiting": false})) };
    let seq = s.state.active_sequence;
    let ghosts = match seq.and_then(|id| Some((base.sequence(id)?, after.0.sequence(id)?))) {
        Some((a, b)) => hyprcut_ghost::ghosts(a, b),
        None => Vec::new(),
    };
    let counts = hyprcut_ghost::counts(base, &after.0, seq, &ghosts);
    Ok(json!({
        "waiting": true,
        "label": label,
        "stale": stale(s),
        "counts": hyprcut_ghost::counts_json(&counts),
        "ghosts": ghosts.iter().map(hyprcut_ghost::ghost_json).collect::<Vec<_>>(),
    }))
}

/// Ends the open turn's step (keeping it), and puts the history back to how it runs normally.
fn restore(s: &mut Session, undo_at: usize, limit: usize, label: &str) {
    s.history.one_step_from = None;
    s.history.limit = limit;
    if let Some(step) = s.history.undo.get_mut(undo_at) {
        step.0 = label.to_string();
        step.3 = None;
    }
    while s.history.undo.len() > limit {
        s.history.undo.remove(0);
    }
    s.history.merge_key = None;
}

/// Ends the turn's step where it stands; the turn stays known as closed until the panel ends it.
fn finish(s: &mut Session) {
    let Some(turn) = s.agent_turn.as_mut() else { return };
    if let State::Open { undo_at, limit, .. } = turn.state {
        let label = turn.label.clone();
        turn.state = State::Closed;
        restore(s, undo_at, limit, &label);
    }
}

/// Hook, before every outermost command, edit and edit group: the door's calls are refused once
/// the film changed, and anything else that edits or walks the history ends the turn's step first.
/// `edits` is false for a command that changes nothing (a read).
pub(crate) fn before_change(s: &mut Session, id: &str, edits: bool) -> Result<()> {
    let Some(turn) = s.agent_turn.as_ref() else { return Ok(()) };
    if turn.epoch != s.document_epoch && !matches!(turn.state, State::FilmChanged) {
        film_changed(s);
    }
    let Some(turn) = s.agent_turn.as_ref() else { return Ok(()) };
    if matches!(turn.state, State::FilmChanged) && s.hyprcut_door && id != END && id != BEGIN {
        return Err(EngineError::Other(format!("`{id}` refused: another film was opened in Tokigami since this agent request started; the request is over")));
    }
    let history = matches!(id, "edit.undo" | "edit.redo") || id.starts_with("history.");
    if matches!(turn.state, State::Open { .. }) && (history || (edits && !s.hyprcut_door)) {
        finish(s);
    }
    Ok(())
}

/// After a command: another film was opened during the turn.
pub(crate) fn after_command(s: &mut Session) {
    if s.agent_turn.as_ref().is_some_and(|t| t.epoch != s.document_epoch && !matches!(t.state, State::FilmChanged)) {
        film_changed(s);
    }
}

fn film_changed(s: &mut Session) {
    let Some(turn) = s.agent_turn.as_mut() else { return };
    if matches!(turn.state, State::Preview { .. }) {
        return; // a proposal waits to be rejected; `stale` says why it cannot land
    }
    // opening a film gave it a history of its own; only undo what the turn set if it is still there
    if let State::Open { undo_at, limit, .. } = turn.state {
        if s.history.one_step_from == Some(undo_at) {
            s.history.one_step_from = None;
        }
        if s.history.limit == usize::MAX {
            s.history.limit = limit;
        }
    }
    turn.state = State::FilmChanged;
}

/// Whether an agent turn is open and still on its film (the panel stops its agent otherwise).
pub fn film_changed_during_turn(s: &Session) -> bool {
    s.agent_turn.as_ref().is_some_and(|t| !matches!(t.state, State::Preview { .. }) && (matches!(t.state, State::FilmChanged) || t.epoch != s.document_epoch))
}
