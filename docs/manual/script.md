---
title: Write a script and cut to it
description: The Script panel keeps your script inside the film. Ctrl+S saves it with the film, Rename names it, Beats to Timeline lays its beats on the timeline as markers to cut to.
order: 25
---

A short film usually starts as a few lines on paper: what we see first, what goes wrong, how it
ends. Tokigami keeps that script inside the film, beside the footage, and can lay its beats on the
timeline, so you cut each part of the story to a mark you can see.

## Where the script lives

A film has one script, and it is part of the film, like a clip in the media panel.
<kbd>Ctrl</kbd>+<kbd>S</kbd> saves the film, and the script goes with it. The line under the
Script panel's toolbar says so, and whether the film has changes that are not saved yet:

> Kept inside promo.tokigami, not saved yet. Ctrl+S saves it with the film.

<kbd>Ctrl</kbd>+<kbd>S</kbd> works while you are still typing a line. The line goes into the save
and stays open, so you can go on writing. The status line at the bottom then says
*Project saved to …, with the script "Promo" inside it*.

On Omarchy, <kbd>Super</kbd>+<kbd>S</kbd> belongs to the desktop, not to the editor. Use
<kbd>Ctrl</kbd>+<kbd>S</kbd>.

### The script as a file

Every save also writes the script as a plain file in the film's folder, in `script/`, named after
the script: `my-film/script/Promo.md`. Open it in any text editor, send it to someone, or hand it
to a tool that reads scripts. [Record a voice-over](/manual/record) reads the same script.

Change that file in another editor, and the next save does not write over it. Tokigami asks
**Use the file's version?**:

- **Use the File's Version**: the file's words become the film's script. <kbd>Ctrl</kbd>+<kbd>Z</kbd>
  takes it back; <kbd>Ctrl</kbd>+<kbd>S</kbd> saves it.
- **Keep the Film's**: the film's script goes over the file.

A film that has never been saved has no folder yet, so there is no file until the first save.

## Bring in your script

Open the Script panel (it sits in the top left on the Edit page, the **lined script** tab). While
the film has no script, the panel shows three ways in:

| Key | Choice | What it does |
|---|---|---|
| `P` | Pick a script file | a `.txt` or `.md` file becomes the film's script, named after the file. The file stays where it was. |
| `Ctrl+V` | Paste it | the text on your clipboard becomes the script |
| `N` | Write it here | a new empty script: a name field opens first (<kbd>Enter</kbd> keeps the name, <kbd>Escape</kbd> keeps "Untitled Script"), then the caret moves to the first line |

The keys work while the Script panel has the keyboard; elsewhere <kbd>P</kbd> and <kbd>N</kbd> stay
the Pen and Rolling Edit tools. Later, **Import Text…** in the toolbar replaces the film's script with
a file (<kbd>Ctrl</kbd>+<kbd>Z</kbd> brings the old one back), and **New** opens the script the film
has: a film keeps one.

Write one beat per line; <kbd>Enter</kbd> starts a new line. Then press <kbd>Ctrl</kbd>+<kbd>S</kbd>.

To give a script another name later, click **Rename** beside the script chooser, or press
<kbd>F2</kbd> while the Script panel has the keyboard. A script is also an item in the media panel
and can be renamed there like any clip.

### Scenes

A beat can be more than one line. Click a line, then **S#**, and give it a scene label (1, 2, 3, or
a word). Every line from that label down to the next one is one beat. Without any scene label,
every line with words is a beat.

## Cut to the beats

1. Open the sequence you are cutting and put the playhead where the film starts.
2. In the Script panel, click **Beats to Timeline** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>B</kbd>).

Each beat becomes a blue marker on the timeline, one after the other from the playhead. A marker
is as long as its words take to say at a calm voice-over pace (150 words a minute), and never
shorter than a second. Its name is *Beat 2:* and the beat's first words; hover it to read the whole
beat.

Now cut: lay the footage for beat 1 under the first marker, beat 2 under the second, and so on.
<kbd>Shift</kbd>+<kbd>M</kbd> jumps the playhead to the next marker and
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd> to the one before. A ripple edit carries the markers
with the cut.

Changed the script? Click **Beats to Timeline** again. The old beat markers go, the new ones come;
your own markers stay. <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes a whole set away in one step.

### A film of a set length

For a two-minute promo, stretch the beats to fill two minutes. This one is not a button yet; ask
it from a shell or an agent (see [Scripts and automation](/manual/automation)):

```bash
tools/falcon/hc run hyprcut.script.beats '{"fit": 120}'
```

`"by": "line"` or `"by": "scene"` picks how the beats split, and `"wordsPerSecond"` sets the pace
(2.5 by default).

## Take the script out of the film

**Export as Text…** writes the script to a plain `.txt` file, one line per line, the way
**Import Text…** reads it back. Scene labels stay in the film; the text file holds only the words.

## Commands

Every button here is a command, so a shell or an agent can do it too:

| Command | Key | What it does |
|---|---|---|
| `hyprcut.script.rename {"item"?, "name"}` | <kbd>F2</kbd> | names the script |
| `hyprcut.script.beats {"item"?, "by"?, "fit"?, "wordsPerSecond"?, "time"?}` | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>B</kbd> | the beats as markers from the playhead |
| `hyprcut.script.exportText {"item"?, "path"}` | | writes the script to a `.txt` file |
| `hyprcut.script.text {"item"?}` | | answers the script as text |
| `hyprcut.script.pick {"path"}` | <kbd>P</kbd> (Script panel) | a file becomes the film's script |
| `hyprcut.script.write {"name"?}` | <kbd>N</kbd> (Script panel) | a new empty script, or the film's script when it has one |
| `hyprcut.script.replace {"text", "name"?}` | | the film's script gets this text, one undo step |
| `hyprcut.script.mirror {"force"?}` | | writes the script file now, as a save does; says `outsideEdit` instead of writing over a changed file, unless `force` |

`item` may be left out when the film holds one script, or in the open editor, where it is the
script the panel shows.

## Not here yet

- A renamed script leaves its old file in `script/`; the next save writes the new name beside it.
- Fountain (the screenplay text format) as an export: only plain text so far.
- Beats from a recorded voice-over: the markers follow a reading pace, not your recorded takes.
  For a voice-over film, [Record a voice-over](/manual/record) lays the takes themselves.
