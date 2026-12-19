---
title: Titles and captions
description: Put text on the picture, shape and arrange it, and add captions that burn in or go out as a file.
order: 50
---

Two kinds of words go on a film. Titles are graphics you place and style one by one. Captions are
the words people say, on a track of their own, with one look for the whole track.

## A title

1. Put the playhead where the title should appear.
2. <kbd>Ctrl</kbd>+<kbd>T</kbd> (Graphics ▸ New Layer ▸ Text). A text graphic lands on a free
   video track above your footage, five seconds long, saying "New Text".
3. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>'</kbd> starts editing its text. Type. What you type
   replaces it.
4. Drag it into place in the Preview. Trim and move the clip on the timeline like any other.

![A text title over the picture in the Preview](img/title-in-preview.png)

Shapes go the same way: <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd> for a rectangle,
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> for an ellipse. **Graphics ▸ New Layer ▸ From file…** puts in a
picture, a logo say.

| Key | What it does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | text left |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | text centred |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> | text right |
| <kbd>Ctrl</kbd>+<kbd>]</kbd> / <kbd>Ctrl</kbd>+<kbd>[</kbd> | layer forward / backward |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>]</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>[</kbd> | to the front / to the back |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>]</kbd> / <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>[</kbd> | select the next / previous layer |

**Graphics ▸ Align to Video Frame** centres it or sets it to an edge in one go. Font, size, colour
and the rest are in the **Properties** panel (Window ▸ Properties). Rulers and
guides help line things up in the Preview: <kbd>Ctrl</kbd>+<kbd>R</kbd> and
<kbd>Ctrl</kbd>+<kbd>;</kbd> with the Preview focused.

**Window ▸ Workspaces ▸ Captions and Graphics** (<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>) lays
the screen out for this work.

## Captions

<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>C</kbd> (Sequence ▸ Captions ▸ Add Caption at Playhead) adds a
caption where the playhead is. The first one makes a caption track (C1) at the top of the timeline.

Click a caption, on the timeline or in the picture, and Properties opens with its text ready to
type in. Fix the word, done. Under the text sits the track's look: font, size, colour, the box
behind the words and its colour, an outline, the distance from the edge and the line spacing. One
change restyles every caption on that track.

| Key | What it does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>C</kbd> | add a caption at the playhead |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>A</kbd> | add a new caption track |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Down</kbd> / <kbd>Up</kbd> | next / previous caption |
| <kbd>Alt</kbd>+<kbd>S</kbd> | split a caption (Text panel) |
| <kbd>Alt</kbd>+<kbd>M</kbd> | merge captions (Text panel) |

Captions made from a transcript start in the Text panel (**Window ▸ Text**). It needs the speech
model the first time; see [Sound](/manual/audio#words-from-the-sound).

## Captions in the export

On the Export page, captions go one of two ways:

- **Burned In, as in the Preview**: part of the picture, for every viewer.
- **Create Sidecar File**: a separate caption file next to the video, for sites that switch them
  on and off.

There is no "none". To leave captions out, hide the caption track in the timeline. File ▸ Export
▸ Captions… writes the caption file on its own. More on the [Export](/manual/export) page.
