---
title: How to record a voice-over
description: Record reads your script to you, a line at a time, and records every take straight into the film's folder. Bring in a script, press start, read what the screen says.
order: 30
---

# Record

Record is where you record the voice-over for your film. You bring in a script with everything
you want to say, press start, and read what the screen says. That's the whole job.

The screen shows one line at a time, big, and asks for each line twice. It hears when you stop
talking and moves on by itself. Every take is checked as you go and saved as its own WAV file in
the film's folder, so when you're done the takes are already where the [VO cut](/vo-cut) looks
for them.

![The Record page before a session: the script, its chapters, where the takes go and the mic](img/workflow-record-start.png)

Open it with the **Record** tab in the top bar, or the record tile on the Start page.

## Before you start: save the film

Record keeps everything in the film's own folder, which Tokigami calls the *box*: the script in
its `script` folder and the takes in `sound/vo/raw`. A new film gets its box when you make it (see
[the film's folder](/manual/saving#the-films-folder)). (If you saved the film inside a folder
called `tokigami` or `hyprcut`, the box is the folder above that one; a box with numbered folders
keeps its takes in `2-sound/vo/raw`.)

A film that isn't saved yet has no box, so there's nowhere to put the script or the takes. Record
says so and gives you a **Save the film** button.

A film saved straight into a folder it shares with other things (your home folder, Documents,
Videos, Desktop, Downloads, or a folder with other films or files in it) has no box either, and
Record writes nothing there. It says why and gives you **Move Film into Its Own Folder** (`M`),
which makes the film a folder of its own and moves it in.

## Bring in the script

The script is the film's script, the one the [Script panel](/manual/script) shows: everything you
want to say. If the film has no script yet, Record shows three ways in:

| key | button | what it does |
|---|---|---|
| `P` | Pick a script file | the `.md` or `.txt` file you pick becomes the film's script. The original stays where it was. |
| `Ctrl+V` | Paste it | the text on your clipboard becomes the film's script |
| `O` | Open the script folder | makes the `script` folder if it's missing and opens it in your file manager, so you can drop a file there yourself |

A film keeps one script: picking or pasting another replaces it, and <kbd>Ctrl</kbd>+<kbd>Z</kbd>
brings the old one back. Every save of the film writes the script to the box's `script` folder as
`<name>.md`; a file there that you changed in another editor is never written over without asking.

How Record reads the script:

- A `## heading` starts a chapter. A script with no headings is one chapter.
- Each paragraph becomes lines on the screen, whole sentences, at most about 170 characters. A
  long sentence is split at the comma that gives the most even pieces.
- Text before the first chapter is a note to yourself and is skipped. So are rules (`---`),
  lines that are all italics, quotes, comments and anything in `[square brackets]`.

A film made before it kept its script inside (older than Tokigami 0.1.1) finds the script you keep
in the box: every `.md` and `.txt` in its `script` or `1-script` folder, and the newest file with
`script` in its name in the box itself or in a `5-notes` or `story` folder. Notes, fixes and cut
lists written about the script are left out. The first one becomes the film's script. When there
is more than one, the start card says "1 of 2 in the box" and `S` takes the next one instead.

## The start card

The start card shows the script, its chapters and how far each one is (done, from line N, not
yet), where the takes go and which mic it listens to.

| key | |
|---|---|
| `Space` | start the chapter |
| `T` | mic test: shows the level so you can set the gain |
| `1` to `9`, `↑` `↓` | pick a chapter |
| `S` | pick another script in the box |
| `P` | bring in another script |
| `L` | listen back |
| `H` | what is this: the card that explains Record |
| `Esc` | back to Edit |

The mic is your voice-over input. With none chosen it's the default input. Pick another in
**Settings › Voice-over**.

## Reading

Press `Space` and the window goes full screen. A three-second count-in listens to the room while
you're quiet, and that sets how loud your voice has to be to count as talking (20 dB over the
room).

Then the line comes up. Read it when it says **READ** in red, and again when it says **ONCE MORE**
in blue. A reading ends 1.2 seconds after you stop talking, so a breath in the middle of a line
doesn't cut you off.

![Reading a line: the line big in the middle, the next one under it, the keys along the bottom](img/workflow-record-reading.png)

| key | while reading |
|---|---|
| `Space` | pause, and go on |
| `R` | read this line again from the top |
| `←` | back a line |
| `→` | skip this line |
| `K` | keep this take, even if the check didn't like it |
| `Esc` | stop. Every take you finished stays saved. |

If it hears no voice for 20 seconds it pauses by itself. While Record is open these keys belong
to it, so `Space` never starts playback behind it.

## Every take is checked

Each take is checked the moment it ends:

- **Clipped**: the level hit the top three times or more. It names the word it happened near, so
  you know where to back off.
- **Too quiet**: the loudest part never got above -30 dBFS.
- **Cut short**: there was less voice than half the time the line should take to read.

A take that fails is still saved, and the line comes up again in yellow with what went wrong. If
you liked it anyway, press `K` to keep it and go on.

![A line asked again in yellow: that was cut short, one more time](img/workflow-record-again.png)

## When a chapter is in

At the end of a chapter you get a card with what happened: lines, takes, minutes recorded, how
many were clean, asked again or kept by hand, and where the files are. "every take is on the
drive" means all of them are written.

![Chapter 1 is in: the counts, the files, and each line with its good takes](img/workflow-record-done.png)

- **Read a line again**: every line of the chapter is listed with its good takes (green at two,
  yellow under). `↑` `↓` pick one, `Enter` reads it twice and comes back here. New takes get new
  numbers, so nothing is replaced.
- **Listen back** (`L`): plays the last good (or kept) take of each line in order, with the line
  on screen. `←` `→` jump a line, `R` reads the line you're hearing again, `Esc` stops.
- **Next** (`Space`) goes on with the next chapter. **Done for today** (`Esc`) goes back.

Come back tomorrow and Record starts where you left off: at the first line that doesn't have two
good takes yet.

## Where the files go

Everything goes in the box, under `sound/vo/raw` (`2-sound/vo/raw` in a box with numbered folders):

```
my-film/
  script/
    my-film-script.md
  sound/vo/raw/
    takes.jsonl
    ch01/
      ch01-l001-t1.wav
      ch01-l001-t2.wav
      ch01-l002-t1.wav
      ...
```

- One WAV per take, mono, 32-bit float, at your mic's rate. `ch01-l002-t3` is chapter 1, line 2,
  take 3.
- Each take is trimmed to half a second before your voice and a little after it.
- `takes.jsonl` has a line for every take: chapter, line, take, the text, what the check said,
  whether you kept it, the file and its length.
- A file is never overwritten.

## From takes to a voice-over

The takes are the raw material. Two ways to turn them into one voice-over on the timeline:

- **[VO cut](/vo-cut)**: your own coding agent runs the VO cut tool on the takes. It finds the
  best reading of every line, drops the stumbles, and puts the cut on your timeline as a new
  sequence.
- **Place the takes as they are**: the command `record.place` lays the last good (or kept) take of
  every line on a new sequence called `vo record 1`, in script order, with a short gap between
  them. Clipped, short and quiet takes never go in. There's no button for it yet; the
  [agent panel](/agents) or a script can run it.

## For agents and scripts

Everything on the page is a command, so an agent can do what you do: `record.page`, `record.state`
(what the screen shows), `record.open`, `record.import`, `record.paste`, `record.folder`,
`record.start`, `record.again`, `record.back`, `record.skip`, `record.keep`, `record.pause`,
`record.stop`, `record.listen`, `record.redo` and `record.place`.
