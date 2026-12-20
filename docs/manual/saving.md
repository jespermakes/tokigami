---
title: Saving and getting work back
description: Save, auto-save, recovery after a crash, undo, and the difference between Close and Close Project.
order: 70
---

You cut real films in this. Losing an afternoon of edits is the one thing an editor must never do,
so there are three nets under you, and you only have to think about the first.

## Save

<kbd>Ctrl</kbd>+<kbd>S</kbd> saves the film to its own file, under the name it already has.

A Tokigami film is a `.tokigami` file. New films and Save As make one. A film from before
18 December 2026 is a `.fcproj` file, and it stays one: it opens, saves and recovers exactly as
before, and Tokigami never renames it. If you want it to be a `.tokigami`, use Save As and pick the
name. Inside, the two hold the same thing.

| Key | What it does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> | Save As: the film goes on under a new name |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>S</kbd> | Save a Copy: a copy is written, you stay in the original |

**File ▸ Revert** throws away everything since the last save, after asking.

## The film's folder

A film is one folder. Everything that belongs to it lands there, laid out the same way every time:

```
Videos/Tokigami/Door/
  Door.tokigami      the film
  footage/           camera files
  sound/
    vo/raw/          your voice-over takes from Record
    vo/cut/          the VO cut
    music/
    sfx/
  art/               stills, graphics, titles
  script/            the script
  exports/           what you export
    rough-cut/       the agent's rough cut
```

**New film** (<kbd>n</kbd> on Start, or **File ▸ New ▸ Project**) asks for the film's name, a
place and, if you like, a script. It makes `<place>/<Film name>/` with every folder above already
in it, so you can see at once where things go, and puts the film file inside. The script you pick
is copied into `script/`; the original stays where it was. The place starts as `Videos/Tokigami`
and then remembers the last one you used.

Record puts its takes in `sound/vo/raw/` and its script in `script/`, exports go to `exports/`
unless you pick somewhere else, and the agent's rough cut works in `exports/rough-cut/`. Nothing
works out a film's paths on its own.

**Footage stays where it is.** Bringing footage in links it in place; nothing is copied. When you
want the film to hold everything, **File ▸ Gather into Film Folder** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>G</kbd>)
copies every linked file that lies outside the folder into it: camera files to `footage/`, sound to
`sound/` (voice-over, music and effects each to their own folder), stills and graphics to `art/`,
each in a folder named after the one it came from. It says how many files and how much first, and
copies only when you say yes. It runs in the background with a progress bar and a Cancel, never
writes over a file that is there (a copy of the same name gets `-2`), and leaves the originals
where they are. Then the film plays from the copies, and the whole relink is one undo step.

### A film in a shared folder

A film saved straight into your home folder, Documents, Videos, Desktop or Downloads, or into a
folder that holds other films or other files, is not in a folder of its own. Tokigami writes no
folders there: Record, Gather and the agent's folders say so and offer **Move Film into Its Own
Folder** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>, also in the File menu). Auto Save
keeps its copies of such a film in Tokigami's own data folder instead, so recovery still finds
them.

Move says where the film will go and asks first. Then it makes `<folder>/<Film name>/` (or
`<Film name>-2/` when that name is taken), saves the film there, takes its kept versions and Auto Save
copies along and removes the old file. Every clip stays linked wherever it is. Move can't be undone, but you can
always move the file back yourself.

### Films with numbered folders

A film whose folder has numbered folders (`1-footage`, `2-sound`, `3-art`, `4-exports`,
`5-notes`), with the film in it or in a `tokigami` folder inside it, keeps that layout: takes go to
`2-sound/vo/raw`, exports to `4-exports`, stills to `3-art`, and nothing is moved or renamed.

## Net one: the crash copy

While a film has unsaved changes, Tokigami writes a copy of it a moment after each change (at most
five seconds behind while you keep working) into its own data folder. It is written on a worker
thread, so you never feel it.

If Tokigami dies (a crash, a power cut, a forced quit), the next start asks:

![The Recover Unsaved Work window: the film's name, when it was saved, and the buttons Discard, Not Now and Recover](img/recover.png)

- **Recover** opens the film with every change you had made. It stays unsaved until you save, so
  look it over, then <kbd>Ctrl</kbd>+<kbd>S</kbd>.
- **Not Now** keeps the copy for later: **File ▸ Recover Unsaved Changes…** brings it back.
- **Discard** throws the copy away.

Tested the hard way: the editor killed mid-edit, restarted, **Recover**, and the unsaved bins were
all back.

## Net two: Auto Save

Every five minutes, if the film changed, a dated copy goes into an **Auto-Save** folder next to the
film file (`my-film-2026-12-17_16-18-39.fcproj` and so on; these copies keep the old ending, and
they open like any film). The newest 20 are kept. Open one with
<kbd>Ctrl</kbd>+<kbd>O</kbd> like any film if you want to go back further than undo reaches.

**Edit ▸ Preferences ▸ Auto Save…** sets how often and how many, and whether the film file itself is
saved too.

## Net three: undo

Every action is one undo step: a cut, a drag, a whole Fix sound, a whole Fix the colours, a
pasted grade.

| Key | What it does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> | Redo |

The **History** panel (Window ▸ History) lists the steps by name. With it focused,
<kbd>Left</kbd> and <kbd>Right</kbd> step back and forward through them.

## Close and Close Project

Two different things, and the keys sit next to each other:

- **Close** (<kbd>Ctrl</kbd>+<kbd>W</kbd>) closes the **sequence** you are looking at. The film stays
  open, the timeline is empty, and a double-click on a sequence in the media panel opens it again.
  Nothing is lost and nothing is asked.
- **Close Project** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd>) closes the **film**. With unsaved
  changes it asks first:

![The Save Project question: Save changes before closing, with Cancel, Don't Save and Save](img/close-project.png)

**Save** saves and closes, **Don't Save** closes and drops the changes, **Cancel** keeps working.
Quitting (<kbd>Ctrl</kbd>+<kbd>Q</kbd>) asks the same way.

## Where things are

- The film: the `.tokigami` file you created (or the `.fcproj` you opened), in the folder you picked.
- Auto-saves: the `Auto-Save` folder beside it.
- Crash copies: `~/.local/share/tokigami/Recovery/`.

Older versions used a folder named `hyprcut` for this. The first start of a newer version moves it.
