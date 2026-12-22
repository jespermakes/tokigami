//! Hyprcut's agent presets (Jesper Makes fork): six ready requests for the agent panel, each a job
//! editors hate doing by hand. A click puts the request text in the request line; the user sends it
//! as it is or edits it first. They also show a new user what the agent is for.
//!
//! Each one was run with the panel's own arguments (`agent_command`, Claude Code, default model) on
//! a copy of the door short (2:53, 77 clips on V1, voice-over on A1, camera sound on A2, vertical
//! 1080x1350) in a hidden lab, 15 Dec 2026, and checked with `sequence_inspect`, a
//! screenshot and one undo. Every one of the six worked on its last two runs in a row. Method,
//! numbers and the candidates that did not make it: our design notes on agent presets, 15 Dec 2026.
//!
//! Undo since 19 Dec 2026 (AG-01): one Ctrl+Z takes back the whole request.
//!
//! AG-11: a preset that is one fixed command needs no model. [`direct`] runs it at once, in
//! milliseconds and for nothing, as one undo step; the model is kept for the jobs that need
//! judgement. Since 19 Dec 2026 Close the gaps and Dissolve every cut run directly too:
//! `sequence.closeGap {}` closes only spans where no track has anything (between In and Out when
//! those are set), and `hyprcut.agent.dissolveCuts` puts a dissolve on cuts only, never on a free
//! edge (`filmcraft_engine::hyprcut_agent_direct`).

/// Closes every gap where nothing plays on any track, moving all tracks together so the sound
/// stays in sync. Gaps that have sound under them (a voice-over running across a hole in the
/// picture) are left alone. Measured: 5 gaps, 248 frames, closed in 35 and 36 s, $0.23 and $0.24;
/// the voice-over kept its place against the picture. One Ctrl+Z reopens the last gap (one undo
/// step per gap).
pub const CLOSE_GAPS: (&str, &str) = ("Close the gaps", "Ripple delete all the empty gaps in the timeline.");

/// A 10-frame cross dissolve, centred, on every cut of the picture track; sound untouched.
/// Measured: 76 dissolves, 65 s, $0.39 and $0.38. One Ctrl+Z removes the last dissolve only (76
/// undo steps), until the panel groups a request into one step.
pub const DISSOLVE_EVERY_CUT: (&str, &str) = ("Dissolve every cut", "Put a short cross dissolve on every cut.");

/// Tags the voice-over clips as dialogue and runs Auto-Match Loudness on them to -16 LUFS.
/// Measured: 20 clips, -22.6 to -15.5 LUFS before, all matched to -16 after, 25 s, $0.18. One
/// Ctrl+Z takes back the loudness match; the dialogue tag stays (a second Ctrl+Z). Since 18 Dec
/// 2026 the agent's Auto-Match in the open window measures off the window's thread on the fix card
/// (`hyprcut_match_card`): the call answers `started` at once, the levels land as one undo step,
/// and `hyprcut.autoMatch.status` gives the result.
pub const LEVEL_VOICE_OVER: (&str, &str) = ("Level the voice-over", "Make every voice-over clip the same loudness, -16 LUFS.");

/// Tags the voice-over as dialogue, gives the music the Duck Under Dialogue preset and writes the
/// ducking keyframes: the music drops 15 dB with 0.8 s fades under each voice line and comes back
/// up between them. Measured: 40 keyframes on the music, 28 and 24 s, $0.21 and $0.19. One Ctrl+Z
/// removes the keyframes; the tag and the preset take two more.
pub const DUCK_MUSIC: (&str, &str) = ("Duck the music", "Duck the music under the voice-over.");

/// Fill frame on every clip, so wide or 4K footage covers the whole frame with no black bars (the
/// sides are cropped in a vertical film). Measured: the 13 letterboxed clips of 77 now fill (HD at
/// 125 %, 4K at 62.5 %), 25 and 22 s, $0.16 through the model. Since AG-11 it runs `clip.fillFrame`
/// itself ([`direct`]): no model, no cost, one Ctrl+Z.
pub const FILL_FRAME: (&str, &str) = ("Fill the frame", "Make every clip fill the frame, no black bars.");

/// Finds clips under 5 frames and covers each with the shot before it (joins the sliver back into
/// its shot, or stretches that shot), so the film keeps its length and nothing else moves.
/// Measured: 3 two-frame slivers fixed, 55 and 47 s, $0.39 and $0.36. One Ctrl+Z takes back the
/// last fix. With a looser text ("remove them without leaving gaps") one run cut the frames out of
/// every track, voice included: keep "so nothing else moves".
pub const FIX_FLASH_FRAMES: (&str, &str) =
    ("Fix flash frames", "Find the flash frames, any clip under 5 frames, and cover each one with the shot before it, so nothing else moves.");

/// The command a preset runs by itself, with its parameters for the open film, when it is one
/// fixed command; None: the preset goes to the agent.
pub fn direct(label: &str, s: &filmcraft_engine::Session) -> Option<(&'static str, serde_json::Value)> {
    if label == CLOSE_GAPS.0 {
        // no parameters: every gap where nothing plays on any track, all tracks moving together
        return Some(("sequence.closeGap", serde_json::json!({})));
    }
    if label == DISSOLVE_EVERY_CUT.0 {
        return Some((filmcraft_engine::hyprcut_agent_direct::DISSOLVE_CUTS, serde_json::json!({"frames": 10})));
    }
    if label != FILL_FRAME.0 {
        return None;
    }
    // every clip of every video track that is not locked: a locked track is his to keep
    let q = s.active_sequence()?;
    let clips: Vec<u64> = q.video_tracks.iter().filter(|t| !t.locked).flat_map(|t| t.items.iter().map(|i| i.id.0)).collect();
    Some(("clip.fillFrame", serde_json::json!({ "clips": clips })))
}

/// The presets, as (button label, request text), in the order the panel shows them.
pub const PRESETS: [(&str, &str); 6] = [CLOSE_GAPS, DISSOLVE_EVERY_CUT, LEVEL_VOICE_OVER, DUCK_MUSIC, FILL_FRAME, FIX_FLASH_FRAMES];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fill_the_frame_runs_without_a_model_in_one_step_and_leaves_locked_tracks() {
        let mut s = filmcraft_engine::Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        assert!(direct(DUCK_MUSIC.0, &s).is_none(), "a judgement job goes to the agent");
        s.execute("timeline.setTrack", json!({"track": "V1", "locked": true})).unwrap();
        let on_locked: Vec<u64> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|i| i.id.0).collect();
        assert!(!on_locked.is_empty(), "the premise: V1 has clips");
        let (cmd, params) = direct(FILL_FRAME.0, &s).unwrap();
        let clips: Vec<u64> = params["clips"].as_array().unwrap().iter().filter_map(serde_json::Value::as_u64).collect();
        assert!(clips.iter().all(|c| !on_locked.contains(c)), "nothing on the locked track: {params}");
        s.execute("timeline.setTrack", json!({"track": "V1", "locked": false})).unwrap();
        let (cmd2, params) = direct(FILL_FRAME.0, &s).unwrap();
        assert_eq!(cmd, cmd2);
        let undo = s.history.undo.len();
        s.execute(cmd, params).unwrap();
        assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    }

    fn gapped() -> filmcraft_engine::Session {
        let mut s = filmcraft_engine::Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s
    }

    #[test]
    fn dissolve_every_cut_lands_on_cuts_only_in_one_step() {
        let mut s = gapped();
        s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        s.execute("sequence.addEdit", json!({"seconds": 2.0})).unwrap();
        let free_edges = |s: &filmcraft_engine::Session| {
            let q = s.active_sequence().unwrap();
            q.video_tracks.iter().flat_map(|t| t.transitions.iter()).filter(|x| x.from.is_none() || x.to.is_none()).count()
        };
        let (undo, free_before) = (s.history.undo.len(), free_edges(&s));
        let (cmd, params) = direct(DISSOLVE_EVERY_CUT.0, &s).unwrap();
        let r = s.execute(cmd, params).unwrap();
        let n = s.active_sequence().unwrap().video_tracks.iter().map(|t| t.transitions.len()).sum::<usize>();
        assert!(n > 0, "dissolves landed: {r}");
        assert_eq!(free_edges(&s), free_before, "none on a free edge");
        assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
        let again = s.execute(cmd, json!({"frames": 10})).unwrap();
        assert_eq!(again["dissolves"], 0, "a cut that has one keeps it: {again}");
    }

    #[test]
    fn close_the_gaps_leaves_a_gap_with_sound_under_it() {
        let mut s = gapped();
        let q = s.active_sequence().unwrap();
        let under = |i: &filmcraft_project::TrackItem| q.audio_tracks.iter().flat_map(|t| t.items.iter()).any(|a| a.start <= i.start && a.end() >= i.end());
        let v1 =
            q.video_tracks.iter().flat_map(|t| t.items.iter()).find(|i| under(i)).map(|i| i.id.0).expect("the premise: a picture clip with sound under it");
        // a hole in the picture only: the sound under it keeps it open
        s.state.linked_selection = false;
        s.execute("edit.clear", json!({"clips": [v1]})).unwrap();
        let before = s.active_sequence().unwrap().duration();
        let (cmd, params) = direct(CLOSE_GAPS.0, &s).unwrap();
        let _ = s.execute(cmd, params);
        assert_eq!(s.active_sequence().unwrap().duration(), before, "the picture hole with sound under it stays");
    }
}
