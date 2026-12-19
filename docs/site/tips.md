---
title: Tips and tricks
description: Small things in Tokigami that save you time, from the keys to the agent.
order: 40
---

# Tips and tricks

Short ones. Each tip is something the editor does today.

The keys here are the defaults on Omarchy. You can change any of them in
**Edit ▸ Keyboard Shortcuts…** (Ctrl+Alt+K), and the menus always show the key you have now, so a
menu never lies to you after you rebind something.

## Speed

**Import without the file dialog.** Ctrl+I opens a picker you drive with the keyboard. It lists
the footage near your film, newest first: the film's own folder, the folders its footage already
comes from, and Downloads. Type to narrow it, Enter imports, and Shift+Enter also puts the files
on the timeline at the playhead. Start the search with `/` or `~` and it browses that folder
instead, so any file is a few keys away.

**Drop footage on the Start page.** The box at the top turns a pile of clips into a new film. With
the Start page open, `i` does the same from the keyboard, `n` makes an empty film, `o` opens one
and `p` opens a Premiere project as a new film.

**A slow drive never freezes the window.** Files are read by workers in the background, so the
editor keeps answering while a cold network drive spins up. The drive is spinning. Time is not.

**It saves for you.** Autosave runs on its own (Settings ▸ Auto Save). If Tokigami ever closes
unexpectedly, the Start page offers to recover the film as it was.

## Keyboard

**The mouse remains optional.** Space plays and stops. J, K and L shuttle back, stop and forward;
press J or L again to go faster.

**Step a frame at a time.** Left and Right move one frame, Shift+Left and Shift+Right five. Up and
Down jump to the previous and next cut.

**Mark a range.** I and O set the in and out points, X marks the whole clip under the playhead.
Shift+I and Shift+O jump back to them.

**Take the range out.** With a range marked, `;` lifts it and leaves a gap, `'` extracts it and
closes the gap.

**Cut at the playhead.** Ctrl+K cuts the clips on the targeted tracks, Ctrl+Shift+K cuts every
track.

**Trim to the playhead.** Q trims the start of the clip back to the playhead and closes the gap, W
does the same for the end. It is the fastest way to take the boring part off a shot.

**Every action is one undo. So try it.** Ctrl+Z undoes, Ctrl+Shift+Z puts it back.

**Two looks.** Ctrl+Alt+Shift+T switches between the Tokigami look and your Omarchy theme. Either
way, change your Omarchy theme and the editor follows at once.

## The timeline

**Zoom where you are looking.** `=` and `-` zoom on the playhead and keep it where it is. `\` fits
the whole film in the window.

**Zoom with the wheel.** Ctrl+wheel or Alt+wheel over the timeline zooms and puts the playhead in
the middle. Shift+wheel scrolls sideways.

**Gap or no gap.** Delete removes the selected clips and leaves a gap. Shift+Delete removes them and
closes it.

**Select without the mouse.** D selects the clip under the playhead. S turns snapping on and off.

**Pick your colours.** View ▸ Timeline Colours has four schemes: Slate, Graphite, Ink and High
Contrast. Right-click a sound track's header to colour sound clips by kind (camera, voice, music,
effects) or by track.

**Edit a caption in place.** Click a caption on the timeline and Properties opens with its text
ready to type. The font, size and colour under it change every caption on that track at once.

**Kits.** Keep the things you use in every film (a logo, a sound, an end card) as folders in a
`kits` folder. Each one gets a button in the media panel, and one click puts it in the film.

**Sort the mess.** The Sort button in the media panel files loose media into bins.

## Audio

**Fix the sound in one click.** Fix the Sound, in the timeline's toolbar, brings the voice-over to
one level, turns loud camera sound down and leaves the rest alone. It is one undo step.

**Nudge a clip's volume.** `]` and `[` turn the selected clip up and down by 1 dB. Hold Shift for
bigger steps. G opens Audio Gain for an exact number.

**Make the music end when the film ends.** Right-click a music clip and choose Fit Music. It cuts
the track on matching bars so it lands on the length you need, and the cuts are shown so you can
move them. Drag the fitted clip's right edge and it fits again to the new length when you let go.

**Take the pauses out.** Transcribe the film (Sequence ▸ Transcribe Sequence…), then Sequence ▸
Transcript ▸ Remove Pauses cuts the long silences out of the talking.

## Colour

**One page for colour.** The Color tab in the top bar puts the picture, the scope, a strip of your
shots, the sliders, the three wheels and the curve on one screen. It grades the shot under the
playhead.

**Copy a grade.** On the colour page, copy grade takes the look off one shot so you can paste it on
another. Reset takes a shot back to how it was filmed.

**Auto balance.** One click takes a colour cast off the shot under the playhead.

**Fix the Colours.** The button on the scope tile shows six looks drawn on your own shot, with a
strength slider and Apply to all clips. Each clip is balanced on its own first, then the look goes
on top. A grade you made by hand is left alone unless you tick the box, and the whole thing is one
undo.

## The agent

**Let your agent cut.** Ctrl+J opens the agent panel. It works with Claude Code or Codex, if you
have one of them installed. You type what the film needs, it does the work in the open film.

**Six ready jobs.** The panel has buttons for the dull ones: Close the gaps, Dissolve every cut,
Level the voice-over, Duck the music, Fill the frame and Fix flash frames.

**The agent can do anything a menu can.** Every button and menu item in Tokigami is a named
command, so you can ask for anything in words.

**See what it did.** Each run shows as one row in the panel, like "7 steps, 1 change". Click it, or
press Enter on it, to see every step.

**It can do the dull parts. The story is still yours.** Every change it makes can be undone, so
ask for the job and decide what stays.

## Record

**A teleprompter for your voice-over.** The Record tab, after Color, reads your script to you one
line at a time and records each line. Save the film first: the script and the takes live next to
it.

**Bring the script in.** On Record's start card, P picks a `.md` or `.txt` file, Ctrl+V pastes the
text, and O opens the script folder. T runs a short microphone test before you start.

**Read, and keep going.** Space starts. After a count-in each line comes up big, you read it twice,
and it moves on by itself after a short quiet.

**Take it again.** While you record, R starts the line again, K keeps the take you just read,
Space pauses and Esc stops.

**Listen back.** L plays the chapter you just read, the last good take of every line. On the card at the
end of a chapter, Up, Down and Enter pick a line to read again.

**Say it like you would tell a friend.** The second take is usually the one.
