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
