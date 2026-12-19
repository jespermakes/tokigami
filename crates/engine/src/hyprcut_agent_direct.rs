//! Tokigami: agent presets that need no model (Jesper Makes fork, AG-11 leftovers, 19 Dec 2026).
//!
//! "Dissolve every cut" went to the model (65 s, $0.39 a run) because the stock transition commands
//! also put a transition on a clip's free edge, which the request does not ask for. This command
//! does exactly the request: a cross dissolve centred on every cut between two clips that touch, on
//! every picture track that is not locked, in one undo step. A cut that already has a transition
//! keeps it; a cut whose clips have too little media past the cut for the dissolve is left as it
//! is and counted, never shortened behind his back.
//!
//! "Close the gaps" needs no command of its own: `sequence.closeGap {}` closes every span where no
//! track has anything, moving all tracks together, in one step (upstream #1986), and leaves a gap
//! that has sound under it, as the preset asks.

use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, has_seq};
use crate::{Result, Session};

pub const DISSOLVE_CUTS: &str = "hyprcut.agent.dissolveCuts";

/// The dissolve's length when none is given, in frames (the preset's measured runs used 10).
const FRAMES: i64 = 10;

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: DISSOLVE_CUTS,
        label: "Dissolve Every Cut",
        menu: &[],
        shortcut: None,
        params: r#"{"frames":i64?, "effect":string?}  (a centred cross dissolve on every cut between two touching clips of the unlocked picture tracks; one undo step)"#,
        enabled: has_seq,
        run: dissolve_cuts,
        journal: true,
        named: NamedKeys::NONE,
    }]
}

/// The incoming clip of every cut that should get a dissolve: two clips touch, the track is a
/// picture track he has not locked, and no transition sits on that cut yet.
fn cuts(s: &Session) -> Vec<u64> {
    let Some(q) = s.active_sequence() else { return Vec::new() };
    let mut out = Vec::new();
    for tr in q.video_tracks.iter().filter(|t| !t.locked) {
        for pair in tr.items.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.end() != b.start {
                continue;
            }
            let covered = tr.transitions.iter().any(|x| x.to == Some(b.id) || x.from == Some(a.id) || (x.start <= b.start && x.end() >= b.start));
            if !covered {
                out.push(b.id.0);
            }
        }
    }
    out
}

fn dissolve_cuts(s: &mut Session, p: &Value) -> Result<Value> {
    let frames = p.get("frames").and_then(Value::as_i64).filter(|f| *f > 0).unwrap_or(FRAMES);
    let effect = p.get("effect").and_then(Value::as_str).unwrap_or("cross_dissolve").to_string();
    let todo = cuts(s);
    let (mut done, mut skipped) = (0usize, Vec::new());
    s.one_undo_step("Dissolve Every Cut", |s| {
        for clip in &todo {
            let r = s.execute("sequence.applyVideoTransition", json!({"clip": clip, "edge": "in", "align": "center", "frames": frames, "effect": effect}));
            match r {
                Ok(_) => done += 1,
                Err(e) => skipped.push(json!({"clip": clip, "why": e.to_string()})),
            }
        }
    });
    Ok(json!({"dissolves": done, "skipped": skipped, "frames": frames}))
}
