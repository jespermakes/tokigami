---
title: A film file made for agents
description: What a .tokigami file gives a coding agent, so it reads a whole film in a few thousand tokens, cuts it by editing numbers and checks it before it saves.
order: 40
---

# A film file made for agents

A film in Tokigami is a `.tokigami` file, and new films and **Save As** make one. An older `.fcproj`
film opens and saves exactly as it was, and only becomes a `.tokigami` if you pick **Save As**
yourself. Inside, a `.tokigami` holds the same film an `.fcproj` does, but it is laid out for an
agent to read, and the editor gives the agent a few tools to work on it with.

## Why it matters

An agent works in text. A film used to be 1 line of compact text, and a short film was about
45,000 tokens of it, with every time counted in ticks (254 016 000 000 a second) and the playhead and
zoom mixed in with the cuts. An agent had to read all of it to change 1 clip, and a wrong key
could leave a film the editor would not open. Now an agent reads a short film as a cut sheet of
about 5,000 tokens, cuts it by editing a few numbers, and checks that the film still opens before
anything is saved. You still make every choice, the agent just gets there faster, and what it
changes lands as steps you can undo.

## A file you can read

A `.tokigami` is written one value per line, indented, always in the same order. The same film
always gives the same file, so one razor cut changes a few dozen lines, and `git diff` shows you
exactly what an edit did.

## The cut sheet

The cut sheet is the open sequence as plain text: one line per clip, then the markers. Here is a
small test film, 4 shots of a forest walk:

```bash
tokigami-cli sheet forest-walk.tokigami
```

```text
# Tokigami cut sheet. Seconds are the truth; the text after # is for reading only.
# Change in/out to move or trim a clip, its track to move it there, src to slip it, the label
# (left out when it is the file's name) to rename it. Put - before a line's id to delete it
# (-c281, -m7); a missing line is refused. A marker line with id m+ adds a marker. Keep the
# stamp: apply refuses a sheet made from another state of the film. Or edit by anchor, with no
# line retyped: `c281#7f3a start 42.0` (keys in out start src track label delete; markers
# at dur name comment delete; m+ at 3.0 name "x" adds). A stale tag is refused with the line now.
sheet 2
sequence 25 "forest walk"  # 25 fps, starts 00:00:00:00, 8 clips, 1 markers, 0 transitions, 0 captions (not listed)
stamp 83bea35dc1ac3feb
root "/films/forest-walk/"
# story notes (read only here; change them with hyprcut.notes.set):
# | A short walk in the forest with an old dog.
# | Open: the lake shot runs long.
# files (./ is under root)
f1   "./01-dawn-forest.mp4"
f2   "./03-old-dog.mp4"
f3   "./05-deer.mp4"
f4   "./08-lake.mp4"
# clips: id track in out src file label
c27#e866    V1     0.000    4.000    1.000 f1   # 00:00:00:00-00:00:04:00 link 26
c33#c285    V1     4.000    9.000    2.000 f2   # 00:00:04:00-00:00:09:00 link 32
c39#55dd    V1     9.000   12.480    0.500 f3   # 00:00:09:00-00:00:12:12 link 38
c48#6f9d    V1    12.480   18.480    3.000 f4   # 00:00:12:12-00:00:18:12 link 47
c28#a838    A1     0.000    4.000    1.000 f1   # 00:00:00:00-00:00:04:00 link 26
c34#d4a8    A1     4.000    9.000    2.000 f2   # 00:00:04:00-00:00:09:00 link 32
c40#9ba0    A1     9.000   12.480    0.500 f3   # 00:00:09:00-00:00:12:12 link 38
c49#1005    A1    12.480   18.480    3.000 f4   # 00:00:12:12-00:00:18:12 link 47
# markers: id at duration name comment
m72#62a7       9.000  0.000 "the deer" ""  # 00:00:09:00
```

Each clip line is its id and anchor (the `#` tag, more on that below), its track, where it starts
and ends on the timeline, where it starts in its file, and the file. Times are in seconds, and the timecode after `#` is a comment for you to
read, so an agent edits the seconds and leaves the rest. To cut the lake shot 2 seconds shorter,
change its end on both lines, picture and sound, and then apply the edited sheet, first as a dry
run to see what it would do:

```text
c48#6f9d    V1    12.480   16.480    3.000 f4
c49#1005    A1    12.480   16.480    3.000 f4
```

```bash
tokigami-cli sheet forest-walk.tokigami --apply edited.txt --dry-run   # what it would do; writes nothing
tokigami-cli sheet forest-walk.tokigami --apply edited.txt             # do it and save the film
```

The dry run answers with the ordinary commands it would run, here two trims:

```text
{
  "applied": 2,
  "commands": [
    { "id": "timeline.trim", "params": { "clip": 48, "delta": -508032000000, "edge": "out", ... } },
    { "id": "timeline.trim", "params": { "clip": 49, "delta": -508032000000, "edge": "out", ... } }
  ],
  "dryRun": true,
  "summary": { "changed": [48, 49], "deleted": [], ... }
}
```

Tokigami compares the edited sheet with the film and runs only what changed, as its ordinary
commands. The rules that keep a sheet from hurting a film:

- **One undo step.** The whole sheet lands as one step, called Apply Cut Sheet.
- **Checked after.** Every clip must end up where its line says. If a neighbour or the end of the
  media gets in the way, the whole step is taken back and the error names the line.
- **The stamp.** A sheet remembers the state it was made from. If the film changed since, apply
  refuses it, so an agent holding an old sheet can't undo what you cut in between:

  ```text
  the film changed since this sheet was made (sheet stamp 83bea35dc1ac3feb, film now 6c7c19e14240305f): make a new sheet, or pass force to apply it anyway
  ```

- **Deleting is marked.** A clip goes only when its line starts with `-` (`-c48`). A line that is
  just missing is refused, so a sheet cut off half way deletes nothing.

The sheet can change where clips sit, trim them, slip them, move them to another track, rename
them and add, change or delete markers. It can't add a clip or swap a clip's file yet, and
transitions, captions and effects are not on it. Apply says so when you try.

For a film that is open in the editor, never apply with the command line: the editor would write
over it on its next save. An agent connected to the open window (see [the agents page](/agents))
reads and applies the sheet there, with the commands `hyprcut.sheet`, `hyprcut.sheet.apply` and
`hyprcut.sheet.edit`.

## Edit by anchor

Retyping whole lines is not the only way. Every clip and marker line starts with an anchor: its id
and a four-letter tag worked out from what the line holds (`c48#6f9d`). An agent names the line by
its anchor and says what to change, and nothing else:

```bash
tokigami-cli sheet-edit forest-walk.tokigami 'c48#6f9d out 16.48' 'c49#1005 out 16.48'
```

```text
{
  "applied": 2,
  "dryRun": false,
  "edits": 2,
  "gone": [],
  "lines": [
    "c48#ca75    V1    12.480   16.480    3.000 f4   # 00:00:12:12-00:00:16:12 link 47",
    "c49#0bb6    A1    12.480   16.480    3.000 f4   # 00:00:12:12-00:00:16:12 link 47"
  ]
}
```

The answer hands back the changed lines with their new anchors, so the agent can go on without
reading the sheet again. The keys are `in`, `out`, `start`, `src`, `track` and `label`, plus
`delete` and, for markers, `at`, `dur`, `name` and `comment`. It is one undo step, called Edit Cut
Sheet, and checked afterwards like a whole sheet. On the open window the same edit runs as
`hyprcut.sheet.edit`.

The tag is the content of the line, so if the line changed since the agent read it, the tag no
longer fits. The edit is then refused whole, nothing changes, and the refusal shows the line as it
is now. Here the agent tries the same clip again with the old tag:

```text
$ tokigami-cli sheet-edit forest-walk.tokigami 'c48#6f9d out 15.0'
hyprcut.sheet.edit: invalid parameters for `hyprcut.sheet.edit`: 1 of 1 edit(s) name a line that is not the film's any more. Nothing was changed; write them again against the lines as they are now.
edit 1 (c48#6f9d): the line changed since it was read; now:
c48#ca75    V1    12.480   16.480    3.000 f4   # 00:00:12:12-00:00:16:12 link 47
```

**What it is worth.** We measured it with agents on a 170 clip film, ten edits each. Anchors send
10 to 40 times less text to the editor. The whole job got only a little cheaper (1.06 times
fewer tokens for Opus, 1.23 for Haiku), a small model finished about twice as fast, and every run
landed all ten edits either way. Anchors were no more reliable than retyping, because retyping
already was: the agents used scripts, and the stamp and the check after already catch a bad
sheet. Reading the sheet is most of the work, and both ways read it.
## A check before anything is saved

`tokigami-cli validate` says whether the editor will open a film, and if not, what is wrong and
where. Here an agent typed `lable` for `label`:

```text
$ tokigami-cli validate typo.tokigami
typo.tokigami: does not open (schema v22)
  error at /project/items/1: missing field `label`
  warning at /project/items/1/lable: `lable` is not a field of ProjectItem: the editor ignores it
```

The warnings are the useful part: a key the editor reads nothing from is the kind of typo it would
otherwise drop without a word. `tokigami-cli schema` prints the whole film file's JSON Schema,
made from the editor's own types, so an agent can see every field before it writes one.

## The view lives somewhere else

The playhead, zoom, scroll and open sequence tabs are not in a `.tokigami`. They go in a small file
in Tokigami's own data folder (`~/.local/share/tokigami/film-views/`). Move the playhead, zoom,
save: the film file stays exactly as it was. An agent reading the file sees only the film, and a
`git diff` shows only edits.

A film that still has its view inside opens at that view. Its first save moves it out.

## Story notes

A film can carry notes: what it is for, who it is for, what is still open. In the editor they sit
on the **Story** row of the Project panel. An agent reads them at the top of the cut sheet, and
the agent panel hands them to the agent as your own words to follow. An agent can add one open
point without retyping the rest (`hyprcut.notes.set` with `append`), and since the notes are not
part of the sheet's stamp, writing them down never makes a sheet the agent holds go stale.

## Notes at the playhead

Story notes are about the whole film. A note at the playhead is about one moment: you press
`Shift+N` on the timeline and write what you want there ([Notes for the agent](/manual/notes)).
In the cut sheet a note is a marker line named `note`, and under the markers comes a block for the
agent with the note's time, your words and the clips under it, each by its anchor:

```text
# markers: id at duration name comment
m34#ee8c      18.000  0.000 "note" "hold the deer two seconds longer"  # 00:00:18:00
# notes from the user, 1 open of 1: anchor at open|done "words", the clips under it, the answers.
# Answer with hyprcut.note.reply {"note":"<anchor>","text":"...","done":true}; change the cut with hyprcut.sheet.edit.
# note m34#ee8c 18.000 open "hold the deer two seconds longer"  # 00:00:18:00
#   under c25#f762 V1 "05-deer.mp4", c26#c835 A1 "05-deer.mp4"
```

The agent changes the cut by anchor, as above, and then answers the note by its anchor:

```text
hyprcut.note.reply {"note":"m34#ee8c","text":"the deer now holds to 22 s, the fox and the lake moved 2 s later","done":true}
```

The next sheet shows the note as done with the answer under it (`#   reply "..."`), and the
timeline shows it too. The answer is one undo step, and the edit before it is another (in the agent
panel the whole request is one step, answers included). The anchor
works as it does for clips: if you changed the note after the agent read it, the answer is refused,
nothing changes, and the refusal hands back the note as it is now:

```text
the note changed since you read it; nothing changed. It is now: m34#ee8c 18.000 open "hold the deer two seconds longer"
```

A note is a plain marker underneath, so the film file needs nothing new for it. An `.fcproj` with
notes opens in a build without the note key too, with the notes as yellow markers named `note`. The block under the markers is comment lines
only: an unchanged sheet still applies as nothing.

## Two smaller views

A whole cut sheet of a long film is a lot to read for one change. Two commands hand an agent only
the part it needs:

- `hyprcut.sheet.note {"note":"m34#ee8c"}` gives the sheet around one note: the note and its
  answers, the clips under it with their handles, then the nearest clips, held to 10 seconds each
  side, 60 lines and 6,000 bytes unless asked for more. A note that changed since is refused, with
  the note as it is now.
- `hyprcut.sheet.diff {"from": 12}` says what changed between two cut sheets, clip by clip: added,
  removed, trimmed, moved. `from` and `to` are each a sequence or the text of a sheet; without `to`
  it is the open sequence. Many clips moved by the same amount fold into one line.

On a made-up film of 2,000 clips the note view took 7 to 8 ms and came to 20 to 60 lines. The diff
after a ripple took 19 to 23 ms and came to 12 lines (806 bytes), where 1,998 clips had moved.

## Alternative takes

An agent can leave a clip its second choices: other takes that could stand in the same place, each
with a reason (`hyprcut.alt.add`). The sheet lists them under the clip:

```text
  # takes 2 (hyprcut.alt.swap or Alt+T swaps in alt 1): now "first pick"
  # alt 1: f3 @12.500 len 2.000 "steadier, but the light is flatter"
```

On the timeline the clip gets a small `+2` in its corner. <kbd>Alt</kbd>+<kbd>T</kbd>, or a click
on it, swaps the next take in. The clip keeps its place and its length, so nothing after it moves.
The take that stood there goes to the end of the list, so pressing on walks through them all and
back to the first. Every swap is one undo step.

## The film's folder

A `.tokigami` lives in a folder of its own, laid out the same way for every film: `footage/`,
`sound/` (with `vo/raw/`, `vo/cut/`, `music/`, `sfx/`), `art/`, `script/` and `exports/`. So an
agent always knows where the script is, where the takes are and where to put what it makes,
without asking. Media paths in the file are stored relative to it when they can be, so a film
folder moved as a whole keeps every link. The [manual](/manual/saving#the-films-folder) has the
details, and how a film that lies in a shared folder gets a folder of its own.

## A lean file

A `.tokigami` is saved lean. A lean file leaves out every
value that equals its default, keeps the standard effects once in the header instead of on every
clip, and writes times in seconds instead of ticks. It comes to about half the size: the short
film from our own tests went from 99,000 to 53,000 tokens. The small test film on this page goes
from 58 KB to 44 KB, because most of it is the fixed part every film has.

A `.fcproj` you open is still saved as a plain `.fcproj`, exactly as before. To save a `.tokigami`
the old, longer way, start Tokigami with `HYPRCUT_LEAN_FILM=off`. To hand a film to an editor
that can't read lean files, use the copy command in the File menu, the one that saves a plain
`.fcproj`: every older version opens that. An older build that meets a lean film says so and
refuses it, it does not guess.

We also tried a folder of small files instead of one film file. For an agent it lost to the cut
sheet: the sheet was about a twelfth of the reading, so it was left out.
