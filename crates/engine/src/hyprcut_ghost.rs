//! Tokigami: what an agent's proposal changes, clip by clip (Jesper Makes fork, AG-06, 19 Dec 2026).
//!
//! An agent turn can end as a proposal instead of landing (`hyprcut.agent.end {"preview":true}`,
//! `hyprcut_agent_turn`): the film goes back to how it was before the turn, and the turn's result
//! waits beside it. This module compares the two sequences and says what the proposal would do to
//! each clip: add it, remove it, move it, trim it or change something else on it, plus the
//! transitions and markers it adds or removes. The timeline draws these as ghosts
//! (`crates/ui-egui/src/hyprcut_ghost.rs`); `hyprcut.agent.preview` hands them to any script.
//!
//! Pure functions of two sequences: no session, no drive, no clock.

use std::collections::BTreeMap;

use filmcraft_project::{ClipId, Project, Sequence, TrackId, TrackItem};
use filmcraft_time::Tick;
use serde_json::{Value, json};

/// What a proposal does to one clip or transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A clip that is not on the timeline now.
    Added,
    /// A clip the proposal takes off the timeline.
    Removed,
    /// The same clip at another time or on another track, same length.
    Moved,
    /// The same clip with another length or another first frame.
    Trimmed,
    /// The same clip in the same place, with something else changed (effects, speed, gain, name).
    Changed,
    /// A cut through a clip: the clip goes on, from the same media at the same speed, as a new
    /// clip from here (`start` = `end` = the cut). The piece before it is not listed as trimmed.
    Cut,
    /// A transition the proposal adds.
    TransitionAdded,
    /// A transition the proposal removes.
    TransitionRemoved,
}

impl Change {
    /// The word scripts read (`hyprcut.agent.preview`).
    pub fn key(self) -> &'static str {
        match self {
            Change::Added => "added",
            Change::Removed => "removed",
            Change::Moved => "moved",
            Change::Trimmed => "trimmed",
            Change::Changed => "changed",
            Change::Cut => "cut",
            Change::TransitionAdded => "transitionAdded",
            Change::TransitionRemoved => "transitionRemoved",
        }
    }
}

/// One ghost: where the proposal puts a clip (or where a removed one is now).
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub change: Change,
    /// The clip; None for a transition.
    pub clip: Option<ClipId>,
    /// The track it is drawn on: the proposal's track, or the current one for a removal.
    pub track: TrackId,
    pub start: Tick,
    pub end: Tick,
    /// Where a moved or trimmed clip is now: its track, start and end.
    pub was: Option<(TrackId, Tick, Tick)>,
    pub name: String,
}

/// The counts a proposal comes to on one sequence, and beyond it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub moved: usize,
    pub trimmed: usize,
    pub changed: usize,
    pub cuts: usize,
    pub transitions_added: usize,
    pub transitions_removed: usize,
    /// Sequence markers the proposal adds, removes, and moves or edits.
    pub markers_added: usize,
    pub markers_removed: usize,
    pub markers_changed: usize,
    /// Other sequences the proposal changes, and sequences it makes.
    pub other_sequences: usize,
    pub new_sequences: usize,
    /// Anything outside the sequences (bins, media, project settings).
    pub project_changed: bool,
}

impl Counts {
    /// Whether the proposal changes nothing at all.
    pub fn is_empty(&self) -> bool {
        *self == Counts::default()
    }
}

fn clips(seq: &Sequence) -> BTreeMap<ClipId, (TrackId, &TrackItem)> {
    seq.all_tracks().flat_map(|t| t.items.iter().map(move |i| (i.id, (t.id, i)))).collect()
}

fn transitions(seq: &Sequence) -> BTreeMap<filmcraft_project::TransitionId, (TrackId, &filmcraft_project::Transition)> {
    seq.all_tracks().flat_map(|t| t.transitions.iter().map(move |x| (x.id, (t.id, x)))).collect()
}

/// What `after` does to each clip and transition of `before`, in timeline order.
pub fn ghosts(before: &Sequence, after: &Sequence) -> Vec<Ghost> {
    let (now, then) = (clips(before), clips(after));
    let mut out = Vec::new();
    for (id, (track, it)) in &then {
        let ghost = |change, was| Ghost { change, clip: Some(*id), track: *track, start: it.start, end: it.end(), was, name: it.name.clone() };
        match now.get(id) {
            None => out.push(ghost(Change::Added, None)),
            Some((t0, old)) if *old == *it && t0 == track => {}
            Some((t0, old)) => {
                let was = Some((*t0, old.start, old.end()));
                let change = if old.duration != it.duration || old.source_in != it.source_in {
                    Change::Trimmed
                } else if old.start != it.start || t0 != track {
                    Change::Moved
                } else {
                    Change::Changed
                };
                out.push(ghost(change, was));
            }
        }
    }
    for (id, (track, it)) in &now {
        if !then.contains_key(id) {
            out.push(Ghost { change: Change::Removed, clip: Some(*id), track: *track, start: it.start, end: it.end(), was: None, name: it.name.clone() });
        }
    }
    let (tn, tt) = (transitions(before), transitions(after));
    for (id, (track, x)) in &tt {
        if tn.get(id).is_none_or(|(t0, old)| *old != *x || t0 != track) {
            out.push(Ghost {
                change: Change::TransitionAdded,
                clip: None,
                track: *track,
                start: x.start,
                end: x.end(),
                was: None,
                name: x.effect.effect.clone(),
            });
        }
    }
    for (id, (track, x)) in &tn {
        if tt.get(id).is_none_or(|(t1, new)| *new != *x || t1 != track) {
            out.push(Ghost {
                change: Change::TransitionRemoved,
                clip: None,
                track: *track,
                start: x.start,
                end: x.end(),
                was: None,
                name: x.effect.effect.clone(),
            });
        }
    }
    fold_cuts(after, &now, &mut out);
    out.sort_by_key(|g| (g.start, g.end));
    out
}

/// Whether `b` goes on from `a`: same media, same speed and direction, touching on the timeline,
/// and its first frame is where `a`'s media ended.
fn continues(a: &TrackItem, b: &TrackItem) -> bool {
    if a.item != b.item || a.speed != b.speed || a.reverse != b.reverse || a.end() != b.start || a.reverse {
        return false;
    }
    let media = a.duration.0 as f64 * a.speed;
    (b.source_in.0 as f64 - (a.source_in.0 as f64 + media)).abs() <= 1.0
}

/// A cut shows as one mark, not as a trimmed clip and an added one: an added clip that goes on
/// from the clip before it becomes a [`Change::Cut`], and a clip whose only change is that a cut
/// now ends it early is no longer listed as trimmed.
fn fold_cuts(after: &Sequence, now: &BTreeMap<ClipId, (TrackId, &TrackItem)>, out: &mut Vec<Ghost>) {
    let mut cut = std::collections::BTreeSet::new();
    let mut ended_by_cut = std::collections::BTreeSet::new();
    for tr in after.all_tracks() {
        for pair in tr.items.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if !now.contains_key(&b.id) && continues(a, b) {
                cut.insert(b.id);
                ended_by_cut.insert(a.id);
            }
        }
    }
    out.retain(|g| {
        let Some(id) = g.clip else { return true };
        // the piece before a cut, which kept its start and first frame: only the cut changed it
        !(g.change == Change::Trimmed
            && ended_by_cut.contains(&id)
            && now.get(&id).is_some_and(|(t0, old)| {
                after.find_item(id).is_some_and(|(t1, it)| *t0 == t1 && old.start == it.start && old.source_in == it.source_in && it.end() < old.end())
            }))
    });
    for g in out.iter_mut() {
        if g.change == Change::Added && g.clip.is_some_and(|c| cut.contains(&c)) {
            g.change = Change::Cut;
            g.end = g.start;
        }
    }
}

fn markers(seq: &Sequence) -> BTreeMap<filmcraft_project::MarkerId, &filmcraft_project::Marker> {
    seq.markers.iter().map(|m| (m.id, m)).collect()
}

/// The counts for the proposal `after` against `before`, looking at sequence `seq` clip by clip.
pub fn counts(before: &Project, after: &Project, seq: Option<filmcraft_project::ItemId>, ghosts: &[Ghost]) -> Counts {
    let mut c = Counts::default();
    for g in ghosts {
        match g.change {
            Change::Added => c.added += 1,
            Change::Removed => c.removed += 1,
            Change::Moved => c.moved += 1,
            Change::Trimmed => c.trimmed += 1,
            Change::Changed => c.changed += 1,
            Change::Cut => c.cuts += 1,
            Change::TransitionAdded => c.transitions_added += 1,
            Change::TransitionRemoved => c.transitions_removed += 1,
        }
    }
    if let Some(id) = seq
        && let (Some(a), Some(b)) = (before.sequence(id), after.sequence(id))
    {
        let (ma, mb) = (markers(a), markers(b));
        c.markers_added = mb.keys().filter(|k| !ma.contains_key(k)).count();
        c.markers_removed = ma.keys().filter(|k| !mb.contains_key(k)).count();
        c.markers_changed = mb.iter().filter(|(k, m)| ma.get(*k).is_some_and(|o| o != *m)).count();
    }
    for (id, item) in &after.items {
        if Some(*id) == seq {
            continue;
        }
        match (before.items.get(id), item.as_sequence()) {
            (None, Some(_)) => c.new_sequences += 1,
            (None, None) => c.project_changed = true,
            (Some(old), _) if old == item => {}
            (Some(_), Some(_)) => c.other_sequences += 1,
            (Some(_), None) => c.project_changed = true,
        }
    }
    if before.items.keys().any(|k| !after.items.contains_key(k)) {
        c.project_changed = true;
    }
    if before.root != after.root || before.settings != after.settings {
        c.project_changed = true;
    }
    c
}

/// A ghost for a script.
pub fn ghost_json(g: &Ghost) -> Value {
    json!({
        "change": g.change.key(),
        "clip": g.clip.map(|c| c.0),
        "track": g.track.0,
        "start": g.start.0,
        "end": g.end.0,
        "was": g.was.map(|(t, a, b)| json!({"track": t.0, "start": a.0, "end": b.0})),
        "name": g.name,
    })
}

/// The counts for a script.
pub fn counts_json(c: &Counts) -> Value {
    json!({
        "added": c.added,
        "removed": c.removed,
        "moved": c.moved,
        "trimmed": c.trimmed,
        "changed": c.changed,
        "cuts": c.cuts,
        "transitionsAdded": c.transitions_added,
        "transitionsRemoved": c.transitions_removed,
        "markersAdded": c.markers_added,
        "markersRemoved": c.markers_removed,
        "markersChanged": c.markers_changed,
        "otherSequences": c.other_sequences,
        "newSequences": c.new_sequences,
        "projectChanged": c.project_changed,
    })
}
