---
title: Bring footage in
description: Quick import, the drop box, the drives, the Media Browser and Premiere projects in Tokigami.
order: 10
---

There are four ways to get footage into a film. The quick one is the keyboard picker.

## Quick import

<kbd>Ctrl</kbd>+<kbd>I</kbd> (File ▸ Import…) opens the quick import picker over the window.

![The quick import picker, browsing a folder](img/quick-import.png)

With nothing typed, it lists the media near your film, newest first: the film's own folder, every
folder its footage already comes from, and your `Downloads` folder. Type a few letters of a name to
narrow the list.

Start the line with `/` or `~` and it browses that folder instead, so any file on the machine is a
few keys away. A folder shows as a row: <kbd>Enter</kbd> on it goes in. You can paste a path too.

### A whole assets folder, kept in step

The first choice in the window imports a whole folder: **Sync *folder*/ into the film**
(<kbd>Ctrl</kbd>+<kbd>Enter</kbd>). It takes the folder you are browsing, or, while you browse
none, the folder your film is saved in. Everything under it comes in, the folder as a bin and each
sub-folder as a bin inside it, so a film folder with `footage/`, `audio/`, `music/` and `stills/`
lands as those bins.

Run it again later on the same folder and it syncs: only the files that are not in the film yet
come in, into the bins that are already there. Nothing is imported twice, and nothing in the film
is moved or removed. Before you press it, the window counts what the folder holds and how much of
it is new ("214 clips in 6 folders, 12 new").

Premiere projects inside the folder are left out, and the status bar says how many; pick a
`.prproj` by itself to import it.

### Several at once

<kbd>Tab</kbd> marks the row under the cursor, a file or a folder. <kbd>Ctrl</kbd>+<kbd>A</kbd>
marks every row listed, after whatever you typed to narrow it; <kbd>Ctrl</kbd>+<kbd>D</kbd> marks
none. <kbd>Enter</kbd> then imports everything marked: files as files, folders as bins (synced, as
above). With the mouse, <kbd>Ctrl</kbd>+click marks a row.

<kbd>Ctrl</kbd>+<kbd>1</kbd> to <kbd>4</kbd> show all files, only video, only audio or only stills.
Folders always show. With one kind shown, <kbd>Ctrl</kbd>+<kbd>A</kbd> marks only files of that kind.

| Key | What it does |
|---|---|
| <kbd>Up</kbd> <kbd>Down</kbd>, <kbd>Page Up</kbd> <kbd>Page Down</kbd> | move through the list |
| <kbd>Enter</kbd> | import the file under the cursor, or everything marked; on a folder with nothing marked, go in |
| <kbd>Shift</kbd>+<kbd>Enter</kbd> | import, and also put the files on the timeline at the playhead, on a free track |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | import the whole folder, new files only |
| <kbd>Tab</kbd> | mark a file or a folder and move down |
| <kbd>Ctrl</kbd>+<kbd>A</kbd>, <kbd>Ctrl</kbd>+<kbd>D</kbd> | mark everything listed, mark nothing |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> … <kbd>4</kbd> | show all, video, audio, stills |
| <kbd>Ctrl</kbd>+<kbd>B</kbd> | close the picker and open the system's file dialog instead |
| <kbd>Esc</kbd> | close |

Every key is also a button in the window, and a command (`hyprcut.import.sync`,
`hyprcut.import.folder`, `hyprcut.import.mark`, `markAll`, `markNone`, `kind`, `go`) that the
command palette and an agent can run. After an import the status bar says what came in, into which
bins, how many were in the film already, and what was left out and why.

The picker reads the folders on a worker thread, so a slow or sleeping drive never holds up the
window. The footer says where it is looking while it reads.

<kbd>Shift</kbd>+<kbd>Enter</kbd> needs a sequence to put the clip on. In a brand new film there is
none yet: the file is imported and the status bar says "no sequence yet, nothing put on the
timeline". Drag the first clip onto the timeline to make one.

## Drop it on the window

Drag files from your file manager onto Tokigami. On the Start page the drop box starts a new film
with them, or adds them to the open one. On the Edit page they go into the bin the media panel
shows. A dropped folder becomes a bin of its own, with its sub-folders as bins inside it. Drop them
on the timeline to place them there too. A dropped film file (`.tokigami`, `.fcproj` or `.prproj`) opens as the
film instead.

## From the drives

**+ From the drives**, in the media panel's row of buttons, opens the same quick import picker.
What you pick lands in the bin you are looking at.

The **media browser** tab, beside the media panel, is a folder tree of your drives and folders.
<kbd>Shift</kbd>+<kbd>O</kbd> opens the selected file in the source monitor (it is imported first),
and <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>I</kbd> imports what is selected there.

## The film picker

<kbd>Ctrl</kbd>+<kbd>O</kbd> (File ▸ Open Project…) opens a picker like quick import, for films. It
looks where your recent films are, in a `projects` folder on any drive mounted under `/mnt`, and in
your home folder. It lists Tokigami films (`.tokigami` and the older `.fcproj`) and Premiere projects (`.prproj`).
<kbd>Enter</kbd> opens the one under the cursor.

## Premiere projects

Tokigami opens Premiere Pro projects (`.prproj`) as a film. There are three ways in:

- On the Start page, press <kbd>p</kbd> (**from premiere**): the film picker, showing only Premiere
  projects.
- File ▸ Open Project… and pick the `.prproj`: it becomes the open film.
- File ▸ Import…: its sequences and media go into the film you have open.

What comes across: bins, media, subclips, every sequence, tracks with their names, lock and mute,
clips with exact times and speed, links, nested sequences, transitions, markers with their colours,
position, scale and rotation with their keyframes, clip volume, and the basic colour sliders.

What does not: captions, the layers of graphics (their text comes as plain text), opacity and blend
modes, other effects, and colour work beyond the basic sliders (looks, curves, wheels). So a graded
film looks ungraded. Nothing is ever saved back to the `.prproj`.

**Finding the footage.** A project made on another machine points at paths that do not exist here
(`C:\Users\...`, `\\server\share\...`). Tokigami looks for each file in this order, and says how it
found it:

1. the path as saved;
2. beside the project, where Premiere saved it relative to the project;
3. a folder you picked for that Windows drive or share, remembered for this project;
4. a folder it guessed: one named like the share under `/mnt`, `/media` or your home folder, used
   only when most of the files it tries are there;
5. a file of that name under the project's folder, only when every copy of that name is the same
   size.

Nothing else. It never picks one of two different files with the same name. When footage is
missing or a folder was guessed, a panel opens, "Footage of the Premiere project": how many files
were found, each Windows drive or share with the folder it maps to and **Change...**, and the list
of missing files with **Find...**. A Find that turns up a file learns its folder, and the rest from
that drive follow.

Reading the project and finding the files happen on a worker thread. A big project on a slow drive
takes a while, and the loading card shows what stage it is at, but the window keeps answering.

The first sequence that opens is the one Premiere's file marks as active. The others are in the
media panel.

## What it reads

To see what Tokigami makes of a file before you import it, ask the command line:
`tokigami-cli probe clip.mp4` prints its codec, size, frame rate, sound and colour as JSON. If a
file will not open, the status bar and the Events panel (Window ▸ Events) say why.
