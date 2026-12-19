---
title: Your first film
description: From footage to an exported file in Tokigami in about ten minutes, by keyboard.
order: 2
---

Ten minutes, four clips, one file at the end. You need some footage in a folder. Anything will do;
the pictures below use test patterns.

## 1. Make the film

Open Tokigami. On the Start page press <kbd>n</kbd>. Give the film a name, pick the folder it
should live in, and press **Create**. The film is saved there as `name.tokigami`, and the page turns
to Edit.

(Or drag footage straight onto the drop box on Start. That makes the film and brings the footage
in at once.)

## 2. Bring the footage in

Press <kbd>Ctrl</kbd>+<kbd>I</kbd>. The quick import picker opens. Type the folder your footage is in,
starting with `/` or `~`, and the list shows what is there.

![The quick import picker](img/quick-import.png)

<kbd>Enter</kbd> imports the file under the cursor; do that once per clip. (<kbd>Tab</kbd> marks
several, and one <kbd>Enter</kbd> then imports them all.) The clips land in the media panel, top
left.

## 3. Put the first clip on the timeline

A new film has no timeline yet. Drag a clip from the media panel onto the empty timeline at the
bottom. Tokigami makes a sequence the size and speed of that clip and puts the clip on it.

## 4. Add the rest

Double-click the next clip in the media panel. It opens in the **source** monitor. Press
<kbd>End</kbd> to put the playhead at the end of your film, then <kbd>.</kbd> (full stop). The clip
goes on the timeline at the playhead. Do the same for each clip.

<kbd>.</kbd> is Overwrite: it lays the clip over whatever is at the playhead. <kbd>,</kbd> is Insert:
it pushes everything after the playhead along to make room.

## 5. Cut

Click in the timeline so it has the focus (its frame turns red). Then:

- <kbd>Space</kbd> plays and stops. <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> play backwards, stop and play forwards.
- <kbd>Ctrl</kbd>+<kbd>K</kbd> cuts the clips at the playhead, picture and sound together.
- <kbd>D</kbd> selects the clip under the playhead, and <kbd>Shift</kbd>+<kbd>Delete</kbd> takes it out and
  closes the gap.
- <kbd>Ctrl</kbd>+<kbd>Z</kbd> puts it back. Every action is one undo.

To take out a stretch: <kbd>I</kbd> where it starts, <kbd>O</kbd> where it ends, then <kbd>'</kbd>
(apostrophe). The stretch goes, and the film closes up behind it.

![A short film on the timeline, with an in and out range marked](img/timeline-range.jpg)

## 6. Save

<kbd>Ctrl</kbd>+<kbd>S</kbd>. Tokigami also keeps a crash copy all the time, so a crash costs you a
second or two at most. [More on saving](/manual/saving).

## 7. Export

Press <kbd>Ctrl</kbd>+<kbd>M</kbd>, or click **Export** in the top bar. Check two things:

- **Range**: if you marked an in and out in step 5, the export takes only that stretch. Pick
  **Entire Source** for the whole film.
- **File Name** and **Location**: where the file goes.

Then press **Export**. The status bar shows how far it is and the time left. The file is an H.264
`.mp4` that plays anywhere. [More on export](/manual/export).

That's a film. Now go and make the one you came for.
