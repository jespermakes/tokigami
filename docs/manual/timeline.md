---
title: The timeline
description: Tracks, cutting, trimming, ripple, the playhead, the in and out range, zoom and the colour schemes of Tokigami's timeline.
order: 20
---

The timeline is the bottom half of the Edit page. It is where the film is cut. Click in it, or
press <kbd>Shift</kbd>+<kbd>3</kbd>, to give it the focus: its frame turns red, and the keys on this
page go to it.

![The timeline: a caption track, three picture tracks, three sound tracks, a marked range and the playhead](img/timeline-only.png)

## What you see

- **The tabs** at the top: one per open sequence. A sequence is one cut of the film; a film can
  hold several. The **×** on a tab closes it (the sequence stays in the media panel).
- **The timecode** top left: where the playhead is.
- **The header buttons**: whether sequences go in as one nested clip or as their clips,
  **Fix sound** ([Sound](/manual/audio)), Snap (<kbd>S</kbd>), Linked Selection, Add Marker
  (<kbd>M</kbd>), and the wrench with the display settings.
- **The ruler**: time, the playhead's flag with its time, the marked range with its length, and
  chapter names from chapter markers.
- **The tracks**: picture tracks (V1, V2, V3) above the line, sound tracks (A1, A2, A3) below it,
  caption tracks (C1) on top when you have captions. Higher picture covers lower picture.
- **Mix**, at the bottom: the level of the whole film.
- **The tools**, down the left side.

### A track's header

Left to right: the source patch (which track a clip from the source monitor goes onto), the lock,
the target button, the track's name, and the switches: sync lock, the eye that turns a picture
track off, and on sound tracks **M** (mute), **S** (solo), the microphone (record onto this track)
and the diamond that shows the volume keyframes.

**Targeting** decides which tracks a key works on: Add Edit, Go to Next Edit Point, Lift and
Extract act on the targeted tracks. A lit name means targeted.

## Moving around

| Key | What it does |
|---|---|
| <kbd>Space</kbd> | play and stop |
| <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> | play backwards, stop, play forwards. Press <kbd>J</kbd> or <kbd>L</kbd> again to go faster |
| <kbd>Left</kbd> <kbd>Right</kbd> | one frame back or on. With <kbd>Shift</kbd>, five frames |
| <kbd>Up</kbd> <kbd>Down</kbd> | the previous or next cut on the targeted tracks. With <kbd>Shift</kbd>, on any track |
| <kbd>Home</kbd> <kbd>End</kbd> | the start or the end of the film |
| <kbd>Shift</kbd>+<kbd>Home</kbd> <kbd>Shift</kbd>+<kbd>End</kbd> | the start or end of the selected clip |

A click on the ruler puts the playhead there; drag on the ruler to scrub.

## Zoom

| Key or move | What it does |
|---|---|
| <kbd>=</kbd> <kbd>-</kbd> | zoom in and out about the playhead |
| <kbd>\\</kbd> | fit the whole film in view |
| <kbd>Ctrl</kbd> or <kbd>Alt</kbd> and the wheel | zoom, and bring the playhead to the middle |
| <kbd>Shift</kbd> and the wheel | scroll sideways |
| the handles of the bar under the tracks | drag to zoom, drag the bar to scroll |

## Putting clips in

- **Drag** a clip from the media panel onto a track.
- **From the source monitor**: double-click a clip in the media panel to open it in the source
  monitor, mark an in and out there if you want part of it (<kbd>I</kbd>, <kbd>O</kbd> while the
  source monitor has the focus), then <kbd>.</kbd> to **overwrite** at the playhead or <kbd>,</kbd>
  to **insert** (everything after the playhead moves along).
- **Quick import**: <kbd>Ctrl</kbd>+<kbd>I</kbd>, then <kbd>Shift</kbd>+<kbd>Enter</kbd> imports and
  places at the playhead on a free track. See [Bring footage in](/manual/import).
- Paste: <kbd>Ctrl</kbd>+<kbd>V</kbd> lays copied clips over what is there, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>
  inserts them.

## Cutting

| Key | What it does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | cut the clips on the targeted tracks at the playhead |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>K</kbd> | cut every track at the playhead |
| <kbd>C</kbd> | the razor tool: click a clip to cut it there. <kbd>V</kbd> goes back to selecting |
| <kbd>D</kbd> | select the clip under the playhead |
| <kbd>Backspace</kbd> | take the selected clips out and leave a gap (also <kbd>Delete</kbd> in the timeline) |
| <kbd>Shift</kbd>+<kbd>Delete</kbd> | take them out and close the gap: a **ripple delete** |
| <kbd>Q</kbd> | take out everything from the cut before the playhead up to the playhead, and close the gap |
| <kbd>W</kbd> | take out everything from the playhead up to the next cut, and close the gap |

<kbd>Q</kbd> and <kbd>W</kbd> are the quickest way to cut: put the playhead where the good part
starts, <kbd>Q</kbd>; where it ends, <kbd>W</kbd>. They work on every targeted track at once, music
included, so the film stays in sync, and the playhead lands on the new cut.

Watch the selection. With a clip selected, <kbd>Q</kbd> and <kbd>W</kbd> trim from that clip's start
or end instead of the nearest cut, and the same stretch leaves every track. On a long music clip
that is a big bite. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> clears the selection first, and
<kbd>Ctrl</kbd>+<kbd>Z</kbd> undoes a bite you did not mean.

## The in and out range

<kbd>I</kbd> marks the in, <kbd>O</kbd> the out. The range shows as a cool band over the tracks, with
its length on the ruler. The out frame is part of the range.

| Key | What it does |
|---|---|
| <kbd>'</kbd> | **Extract**: take the range out of the targeted tracks and close the gap |
| <kbd>;</kbd> | **Lift**: take the range out and leave a gap |
| <kbd>Shift</kbd>+<kbd>I</kbd> <kbd>Shift</kbd>+<kbd>O</kbd> | go to the in or the out |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>X</kbd> | clear both |
| <kbd>X</kbd> | mark the clip under the playhead as the range |
| <kbd>Alt</kbd>+<kbd>K</kbd> | play the range |

<kbd>I</kbd> and <kbd>O</kbd> mark whichever panel has the focus: the timeline, or the clip in the
source monitor. If the range does not appear on the timeline, click in the timeline first.

The range also decides what an export takes. See [Export](/manual/export).

## Trimming

Drag the end of a clip to make it longer or shorter. Which tool you hold decides what happens to
the rest of the film:

| Tool | Key | Dragging a cut does |
|---|---|---|
| Selection | <kbd>V</kbd> | moves this end only; a gap opens or the clip covers its neighbour |
| Ripple Edit | <kbd>B</kbd> | moves this end, and the rest of the track follows |
| Rolling Edit | <kbd>N</kbd> | moves the cut between two clips; the film keeps its length |
| Slip | <kbd>Y</kbd> | shows a different part of the clip in the same place |
| Slide | <kbd>U</kbd> | moves the clip between its neighbours, which give and take |
| Rate Stretch | <kbd>R</kbd> | changes the clip's speed to fit the new length |

By keyboard: <kbd>Shift</kbd>+<kbd>T</kbd> (Sequence ▸ Trim Edit) picks the cut nearest the playhead
for trimming. <kbd>Alt</kbd>+<kbd>Left</kbd> and <kbd>Alt</kbd>+<kbd>Right</kbd> then trim it by a frame,
with <kbd>Shift</kbd> by more. <kbd>E</kbd> moves the selected cut to the playhead.

Clips you select move with <kbd>Ctrl</kbd>+<kbd>Left</kbd> and <kbd>Ctrl</kbd>+<kbd>Right</kbd> (a frame;
with <kbd>Shift</kbd>, five) and up or down a track with <kbd>Alt</kbd>+<kbd>Up</kbd> and
<kbd>Alt</kbd>+<kbd>Down</kbd>.

## Snapping and linking

- **Snap** (<kbd>S</kbd>, or the magnet in the header): clips and the playhead jump to cuts,
  markers and the playhead as you drag.
- **Linked Selection** (the chain in the header): a clip's picture and its sound are picked as
  one. <kbd>Ctrl</kbd>+<kbd>L</kbd> unlinks or links the selected clips.

## Markers

<kbd>M</kbd> adds a marker at the playhead; on a frame that has one, it opens that marker to edit.
<kbd>Shift</kbd>+<kbd>M</kbd> and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd> go to the next and
previous. Markers ▸ Add Chapter Marker… makes a chapter: its name shows on the ruler, so a long film
reads like a table of contents.

## Transitions

<kbd>Ctrl</kbd>+<kbd>D</kbd> puts the default picture transition on the cut nearest
the playhead, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> the default sound one, and
<kbd>Shift</kbd>+<kbd>D</kbd> both on the selected clips. Others are in the **effects** tab, top
right, under Video Transitions and Audio Transitions: drag one onto a cut.

## How it looks

- Each clip shows its name and its first and last frame. The wrench in the header switches that to
  **Head** (the first frame only) or **Continuous** (pictures all along), and turns waveforms and
  names off and on.
- A cut is a visible seam.
- Sound clips are coloured by what they are: camera sound, voice, music or effects. The kind comes
  from the track's name: call a track VO, MUSIC or SFX and its clips take that colour.

**Timeline colours.** View ▸ Timeline Colours has four schemes: **Slate** (the default),
**Graphite**, **Ink** and **High Contrast**. Each sets the greys of the headers, the lanes, the
ruler and the line between picture and sound, the colour of the range, and the sound colours. The
playhead stays red in all of them.

**Sound colours.** Right-click a sound track's header: **Track Colour** picks one of eight colours
for that track (kept in the film), and **Colour for Every ... Track** picks it for every track of
that kind, in every film.

With the Follow Omarchy [look](/manual/look), the timeline takes its colours from your Omarchy
theme, and the scheme only decides how strongly the parts stand apart.

## Sequences

<kbd>Ctrl</kbd>+<kbd>N</kbd> makes a new sequence, and asks its size, speed and tracks. Sequence ▸
Sequence Settings… changes them later. A first clip dropped on an empty timeline makes a sequence
to match that clip, which is usually what you want.

<kbd>Ctrl</kbd>+<kbd>W</kbd> closes the sequence's tab. The film stays open: double-click the
sequence in the media panel to open it again. See [Close and Close Project](/manual/saving#close-and-close-project).

Every key the timeline knows is on [Every key](/manual/keys).
