---
title: The media panel
description: Bins, the kind tabs, kits and Sort in Tokigami's media panel, where everything in a film lives.
order: 12
---

The media panel is the **project** tab at the top left of the Edit page. It holds everything in
the film: footage, sound, stills, graphics and the sequences you cut them into. <kbd>Shift</kbd>+<kbd>1</kbd>
brings it forward.

![The media panel: kind tabs, kits, Sort and the footage in a bin](img/media-panel.png)

## The kind tabs

The row of tabs at the top shows one kind of thing at a time: **All**, **Footage**, **Sound
effects**, **Music**, **Voice-over** and **Graphics**. In a narrow panel they shorten to SFX and VO.

A tab is a view of the bin of that name at the top of the film, the bins that Sort and the kits
fill. A kind with no bin yet looks faint, and the status line tells you Sort makes it.

## Bins

A bin is a folder inside the film. It holds clips and other bins. Nothing on your drive moves.

- <kbd>Ctrl</kbd>+<kbd>B</kbd> makes a new bin. <kbd>Shift</kbd>+<kbd>B</kbd> makes one from the selected items.
- Double-click a bin to go in. The trail above the list (`first-film.tokigami / Footage`) shows where
  you are, and every part of it is a button that goes back up.
- Drag clips onto a bin to move them in.

## Sort

**Sort**, at the right end of the row of buttons, files the media that lies loose at the top of
the film into bins: Footage, Voice-over, Music, Sound effects, Graphics and Sound. Inside each, a
folder your files come from gets its own bin when it gives three files or more. It is one undo
step.

Sort leaves alone what you put in a bin yourself, and the sequences. How it decides what a file is:

- sound by the name of the track it lies on (a track called VO, or MUSIC), then by words in its
  path (vo, sfx, sound effects, music), then a stock music name; anything else is Sound;
- stills are Graphics, and so is video from a folder called graphics, cards or titles;
- everything else is Footage.

To sort everything again, including what is already in bins, run the command with
`{"all": true}` (`hyprcut.bins.sort`, see [automation](/manual/automation)).

## Kits

A kit is a folder of files you use in almost every film: your sound effects, your music, a logo.
Every folder inside your kits folder shows as a button in the media panel, **+ Sound effects**,
**+ Music** and so on.

- Click a kit's button and its files land in a bin of the same name, with the folders inside the
  kit as bins inside it. One undo step. Files already in the film are not added twice.
- The button shows a tick once the whole kit is in the film.
- A new kit is a new folder. No setting and no restart: the panel looks at the kits folder again
  every 20 seconds, on a worker thread.

Where the kits folder is: the first drive under `/mnt` with a `kits` folder at its top, and
otherwise `kits` in Tokigami's data folder (`~/.local/share/tokigami/kits`). Make a folder there and
put a folder of files in it, and you have a kit. To point it somewhere else, run the command
`hyprcut.kit.home {"folder": "/path/to/kits"}` from a script or the agent. There is no button for
that yet.

## Views and finding things

The buttons along the bottom of the panel switch between a list, icons and a free layout, set the
thumbnail size, sort the icons, search, and make bins and new items. **Search** at the top filters
what you see as you type. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> jumps to it.

Move the mouse sideways over a clip's picture to scrub through it without opening it
(<kbd>Shift</kbd>+<kbd>H</kbd> turns that off and on). <kbd>I</kbd> and <kbd>O</kbd> while you scrub mark
an in and an out on that clip.

## Labels

Every item has a colour label. Change it under Edit ▸ Label. The colours and their names are in
Edit ▸ Preferences ▸ Labels.

## Known rough edge

In the default panel width, the **+ From the drives** button overlaps the last kit button. Widen
the panel, or use <kbd>Ctrl</kbd>+<kbd>I</kbd>, which opens the same picker.
