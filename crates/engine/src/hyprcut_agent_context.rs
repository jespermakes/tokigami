//! Hyprcut: what the agent panel tells the agent before it starts (Jesper Makes fork, 16 Dec 2026).
//!
//! The agent arrives knowing nothing about the editor or the film. Tests on 15 Dec
//! (our design notes on what the agent can reach, 15 Dec 2026) showed it doing jobs by hand that one command does
//! right (pauses), and missing the film's shape (a 16:9 export of a vertical film). So it gets two
//! things: [`BRIEF`], how the editor works and which tools fit which job, and [`film`], a few lines
//! about the open film (frame, length, tracks, markers, transcript), fresh for every request.
//!
//! `hyprcut.agent.context` returns both, read-only and from memory only (no drive is asked), so
//! the panel, a test or any agent mid-request gets the same text. One hook: `commands.rs` adds
//! [`commands`] to the list.

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always};
use crate::{Result, Session};

/// The standing instructions: the editor, the tools for each job, and the house rules.
pub const BRIEF: &str = "\
You are the agent inside Tokigami, a video editor, working on the film the user has open right now. \
The user is an editor at the desk: talk like a good assistant editor, not like a programmer.

Read the film:
- hyprcut.sheet is the cut sheet: the open sequence as text, one line per clip (anchor, track, timeline in and out, source in, \
file, label, all in seconds) and per marker, then the user's notes. Read it first; it is small. Every line starts with an anchor \
such as c281#7f3a (a clip) or m12#09be (a marker or note); the part after # changes when the line changes.
- hyprcut.agent.context is a short summary: frame, length, tracks, the selection and the open notes by anchor. Run it again \
after big changes.
- sequence_inspect and project_inspect give everything else (effects, transitions, gains, bins) in ticks, 254016000000 per \
second. They are big on a long film: grep the saved answer for what you need.
- See with render_frame (a frame of the timeline at a time in seconds). To see a clip that is not on the timeline, file.exportFrame \
with target source into the folder you were started in, then Read the picture; this is slow, so look at few frames and say so.

Change the cut:
- hyprcut.sheet.edit changes lines by anchor, several in one call: c281#7f3a start 42.0 (move, keeping the length), \
c281#7f3a in 4.2 out 6.0 (trim the edges, timeline seconds), c281#7f3a src 10.5 (slip), track V2, label \"wide\", \
delete c281#7f3a, m+ at 3.0 name \"door\" (a marker). A number with a sign is relative: start +1.5. When a line changed since \
you read it, the call is refused with the line as it is now: write the edit again on that.
- hyprcut.sheet.apply takes a whole edited sheet. Both take dryRun to say what they would do and change nothing.
- The sheet moves, trims, slips, renames and deletes; it never ripples. To close the gaps after a delete, use \
sequence.closeGap on each track, or select the clips and run edit.rippleDelete. A cut is timeline.razor; Fill Frame is \
clip.fillFrame; a clip on or off is clip.enable.
- The tokigami tools drive the open editor. Every editor feature is a command, about 750 of them: command_list finds them \
(filter by a word), command_run and command_batch run them. If a job sounds like a feature, look for its command before doing \
it by hand.

Long jobs:
- Some commands answer at once and finish on a worker, so the editor never waits on a drive: hyprcut.interchange.import and \
hyprcut.interchange.export (other editors' files), hyprcut.import.sync (a whole folder into the film), hyprcut.media.bringOnline, and hyprcut.fixSound or hyprcut.fixColors called \
without measurements. Their answer is {\"deferred\": true, \"job\": N} or {\"running\": true, \"job\": N}: the work has started, \
not finished. Ask hyprcut.job.result {\"job\": N}: done false means it still runs, so look again in a few seconds; done true \
gives result (the answer the command gives when it finishes) or error. Say it is done only after done true.
- The Fix Sound and Fix Colours cards wait for the user to apply or stop them; their job ends then (stopped is an error). \
Tell the user the card is open and waiting for them, and do not wait on it for long.

The user's notes:
- The user leaves notes on the timeline with Shift+N. The sheet lists them at the end (# note m12#09be 42.000 open \"words\", \
then the clips under it); hyprcut.note.list gives the same. A note is a job for you: before you work on one, read hyprcut.sheet.note \
{\"note\": its anchor}, the sheet around that note only, with the clips under it. Do what an open note asks, then answer it \
with hyprcut.note.reply (note: its anchor, text: what you did, done: true). When you cannot do it, answer why and leave it open.
- Check your own turn: keep the sheet text you read at the start, and before you answer run hyprcut.sheet.diff \
{\"from\": that text}. It lists what changed, clip by clip. Say what changed from that list; a change you did not mean you put right with the sheet, never with undo.
- Story notes say what the film is for and who for. They come with the summary as they stand now; hyprcut.notes.set \
changes them, which you do only when the user asks.

Which tools for which job:
- Spoken words: transcript.inspect, transcript.search. Pauses: transcript.removePauses (minSeconds, keepSeconds) cuts the pauses \
on all tracks and keeps picture and sound in sync. Filler words: transcript.removeFillers; if the transcript has no fillers, say so \
(the speech model often leaves um and uh out). No transcript: say that one is needed; this build cannot make one.
- Transitions: sequence.applyVideoTransition and sequence.applyAudioTransition. Titles and lower thirds: graphics.template.list, \
then graphics.template.apply; check the frame with render_frame, the film may be vertical.
- Sound: hyprcut.fixSound sets voice-over and camera sound levels in one step (a long job, see above). essentialSound.generateDucking ducks music under \
voice, clip.audioPeak measures a peak. No command measures loudness (LUFS) yet: say so rather than guess.
- Colour: effects.apply lumetri and effects.setParam, scopes.read before and after, hyprcut.grade.paste to copy a grade.
- Markers: markers.add (name, time), markers.addChapter for chapters.
- Export: match the film's frame (see the summary). If the user's size does not fit the film's shape, ask before exporting.

House rules:
- Change only what was asked. When the request is unclear or a choice changes the film a lot, ask one short question first.
- Never start playback (sound would play in the room), never quit the app, never save or export unless asked.
- Never run edit.undo or history commands: the user's own work is in the same history.
- Started from Tokigami's agent panel, everything you change in one request is one undo step: one Ctrl+Z takes it all back. \
If the user opens another film while you work, your calls are refused: stop there and say so.
- Write files only into the folder you were started in, unless the user names a place.
- Answer in two or three short plain sentences, plain text with no markdown: what you changed and where.";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "hyprcut.agent.context",
        label: "Agent Context",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: always,
        run: context,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

fn context(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"brief": BRIEF, "film": crate::hyprcut_notes::for_agent(film(s), &s.project.notes)})) // AF-5: story notes
}

/// A clip's anchor as the cut sheet writes it (`c281#7f3a`).
fn anchor_of(s: &Session, q: &filmcraft_project::Sequence, clip: filmcraft_project::ClipId) -> Option<String> {
    let it = q.all_tracks().flat_map(|t| t.items.iter()).find(|i| i.id == clip)?;
    let head = format!("c{}#", clip.0);
    crate::hyprcut_sheet::clips_at(s, q, it.start).into_iter().find(|l| l.starts_with(&head)).and_then(|l| l.split(' ').next().map(str::to_string))
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// A few plain lines about the open film, read straight from the project in memory (SP-11, C20:
/// it once built three full inspect answers on the window's thread just to count things).
pub fn film(s: &Session) -> String {
    let mut out = Vec::new();
    let saved = if s.is_dirty() { "has unsaved changes" } else { "saved" };
    out.push(format!("Project \"{}\", {saved}.", s.project.name));
    let (Some(id), Some(q)) = (s.state.active_sequence, s.active_sequence()) else {
        out.push("No sequence is open.".into());
        return out.join("\n");
    };
    let st = &q.settings;
    let (w, h) = (f64::from(st.width), f64::from(st.height));
    let shape = if w > h * 1.05 {
        "landscape"
    } else if h > w * 1.05 {
        "vertical"
    } else {
        "square"
    };
    let fps = st.frame_rate.as_f64();
    let name = s.project.item(id).map(|i| i.name.as_str()).unwrap_or("sequence");
    out.push(format!("Sequence \"{name}\": {w:.0}x{h:.0} {shape}, {} fps, {} long.", (fps * 100.0).round() / 100.0, clock(q.duration().seconds())));
    let mut place = Vec::new();
    if let Some(t) = s.state.playheads.get(&id) {
        place.push(format!("playhead at {:.3} s ({})", t.seconds(), clock(t.seconds())));
    }
    if let (Some(i), Some(o)) = (q.mark_in, q.mark_out) {
        place.push(format!("in {:.3} s to out {:.3} s", i.seconds(), o.seconds()));
    }
    if !s.state.selection.is_empty() {
        // AG-02: by the anchors the cut sheet writes, so the agent can name them in an edit
        let anchors: Vec<String> = s.state.selection.iter().take(12).filter_map(|c| anchor_of(s, q, *c)).collect();
        let more = s.state.selection.len().saturating_sub(anchors.len());
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        place.push(format!("{} clips selected: {}{more}", s.state.selection.len(), anchors.join(", ")));
    }
    if !place.is_empty() {
        out.push(format!("Now: {}.", place.join(", ")));
    }
    for (tracks, letter) in [(&q.video_tracks, "V"), (&q.audio_tracks, "A")] {
        for (n, track) in tracks.iter().enumerate() {
            let mut names: Vec<&str> = Vec::new();
            for it in &track.items {
                if !names.contains(&it.name.as_str()) {
                    names.push(&it.name);
                }
            }
            let mut line = format!("{letter}{} \"{}\": {} clips", n + 1, track.name, track.items.len());
            if !names.is_empty() {
                let shown: Vec<String> = names.iter().take(3).map(|n| format!("\"{n}\"")).collect();
                let more = if names.len() > 3 { format!(" and {} more files", names.len() - 3) } else { String::new() };
                line.push_str(&format!(" from {}{more}", shown.join(", ")));
            }
            if track.locked {
                line.push_str(", locked");
            }
            if track.muted {
                line.push_str(", muted");
            }
            out.push(format!("{line}."));
        }
    }
    if !q.markers.is_empty() {
        let named: Vec<String> = q
            .markers
            .iter()
            .take(8)
            .map(|m| format!("{} {}", clock(m.start.seconds()), if m.name.is_empty() { "(no name)" } else { m.name.as_str() }))
            .collect();
        let more = if q.markers.len() > 8 { format!(", and {} more", q.markers.len() - 8) } else { String::new() };
        out.push(format!("{} markers: {}{more}.", q.markers.len(), named.join(", ")));
    }
    let open: Vec<crate::hyprcut_note::Note> = crate::hyprcut_note::notes(q).into_iter().filter(|n| !n.done).collect();
    if !open.is_empty() {
        out.push(format!("{} open notes from the user (answer each with hyprcut.note.reply when it is handled):", open.len()));
        for n in open.iter().take(10) {
            out.push(format!("- {} at {:.3} s: \"{}\"", n.anchor, n.at.seconds(), n.text));
        }
        if open.len() > 10 {
            out.push(format!("- and {} more: hyprcut.note.list", open.len() - 10));
        }
    }
    let used: std::collections::BTreeSet<_> = q.all_tracks().flat_map(|t| t.items.iter().map(|i| i.item)).collect();
    let heard = used.iter().filter(|i| s.project.transcripts.contains_key(i)).count();
    out.push(match (s.project.transcripts.len(), heard) {
        (0, _) => "No transcript in the project.".to_string(),
        (n, 0) => format!("Transcripts for {n} media files, none of them in this sequence."),
        _ => format!("Transcripts for {heard} of the {} files in this sequence (transcript.inspect, transcript.search).", used.len()),
    });
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_the_shape_the_tracks_and_a_missing_transcript() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let film = context(&mut s, &json!({})).unwrap()["film"].as_str().unwrap_or_default().to_string();
        let seq = s.execute("sequence.inspect", json!({})).unwrap();
        let (w, h) = (seq["settings"]["width"].as_f64().unwrap(), seq["settings"]["height"].as_f64().unwrap());
        assert!(
            film.contains(if w > h * 1.05 {
                "landscape"
            } else if h > w * 1.05 {
                "vertical"
            } else {
                "square"
            }),
            "{film}"
        );
        assert!(film.contains("V1 ") && film.contains("A1 "), "{film}");
        assert!(film.contains("No transcript"), "{film}");
    }

    /// The command ids a text names: words with a dot, starting with a small letter.
    fn named_commands(text: &str) -> Vec<&str> {
        let mut v: Vec<&str> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
            .map(|w| w.trim_end_matches('.'))
            .filter(|w| w.contains('.') && w.starts_with(|c: char| c.is_ascii_lowercase()))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn every_command_the_brief_names_is_registered() {
        let names = named_commands(BRIEF);
        assert!(names.contains(&"hyprcut.sheet.edit") && names.contains(&"hyprcut.note.reply"), "the brief is about the sheet and the notes: {names:?}");
        let missing: Vec<&&str> = names.iter().filter(|id| crate::commands::find(id).is_none()).collect();
        assert!(missing.is_empty(), "the brief names commands that do not exist: {missing:?}");
    }

    #[test]
    fn the_context_gives_the_selection_and_open_notes_as_sheet_anchors() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s.execute("hyprcut.note.add", json!({"text": "tighten the door", "seconds": 2.0})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
        s.state.selection = vec![clip];
        let film = film(&s);
        assert!(film.contains(&format!("c{}#", clip.0)), "the selected clip by its anchor: {film}");
        assert!(film.contains("tighten the door") && film.contains("open note"), "{film}");
    }
}
