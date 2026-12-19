---
title: Notes for the agent
description: Shift+N leaves a note on the timeline at the playhead. Your agent reads it in the cut sheet, makes the change, answers in the note and marks it done.
order: 22
---

Watching a cut, the thing that's off is usually in one place: the deer leaves too soon, or the
drone shot runs long. <kbd>Shift</kbd>+<kbd>N</kbd> writes it down right there, at the playhead, and
the note stays on the timeline. When an agent works on the film later, it reads the notes, makes
the changes, answers each note and marks it done, and the answers wait on the timeline for the
editor to read and keep or throw away. The note says what the film needs and the agent does the
fiddly trimming, so every creative choice is still a person's.

## Leave a note

1. Put the playhead where the problem is.
2. Press <kbd>Shift</kbd>+<kbd>N</kbd> (or **Markers ▸ Note at Playhead**). A small box opens on the
   timeline at the playhead, with the caret in it.
3. Type what you want and press <kbd>Enter</kbd>. <kbd>Escape</kbd> closes the box and adds
   nothing.

![The note box open on the timeline at 00:00:18:00, over the deer clip](img/note-box.png)

The key works from any panel, so you can leave a note while you watch in the preview. Your
keyboard goes back where it was when the box closes.

A note shows on the timeline as a thin yellow line through the tracks, with its first words at the
top. Hover it to read the whole note and the agent's answers. Click it to open it again.

## Change or delete a note

On a frame that already holds a note, <kbd>Shift</kbd>+<kbd>N</kbd> opens that note instead of a
new one. Change the words and press <kbd>Enter</kbd>. Empty the box, or press its **Delete note**
button, to take the note away.

<kbd>Alt</kbd>+<kbd>N</kbd> moves the playhead to the next open note, and
<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> to the one before; both pass over notes that are done. A
note is a marker underneath, so <kbd>Shift</kbd>+<kbd>M</kbd> and
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd> jump from marker to marker too.

## Send them all

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> sends every open note to the agent panel as one
request, each with its place and the clips under it. The agent works through them, and the lot is
one undo step.

## What the agent does with it

An agent that works on the open film (the [agent panel](/agents), or your own agent connected to
Tokigami) reads the film as a [cut sheet](/film-format). Your notes are in it, each with its time,
your words and the clips under it. The agent changes the cut, then writes its answer into the note
and marks it done. The label on the timeline then ends in "· done", and the hover shows what the
agent did:

![A note marked done: the hover shows the note and the agent's answer](img/note-answered.png)

In the agent panel the whole request is one undo step, the edits and the answers together, and it
waits on the timeline for you to keep it (<kbd>Alt</kbd>+<kbd>A</kbd>) or throw it away
(<kbd>Alt</kbd>+<kbd>R</kbd>) first: [its edit waits for you](/agents#its-edit-waits-for-you). Your
own agent in a terminal works command by command: there each answer is one undo step, and the edit
the agent made before it is a step of its own.

A note changed while the agent was busy gets no answer to its old words: the answer is refused,
nothing changes, and the agent is handed the note as it stands now to try again.

## Good to know

- **Notes stay with the film.** They are saved in the film file like any marker, in a `.tokigami`
  and in an `.fcproj`.
- **Nothing is sent anywhere.** A note is text in the film, and only an agent started on this
  machine reads it.
- **New, and lightly tried.** The answers and the refusals were tested with a scripted stand-in
  for an agent. How well a real agent reads and answers a stack of notes is not measured yet.
- **No agent needed to write one.** Notes work as reminders to yourself too.
- **Story notes are something else.** The **Story** row in the Project panel holds what the whole
  film is about, for the agent to read at the top of the cut sheet.
