---
title: The Start page
description: What the Start page in Tokigami does, its keys, and the steps from voice-over to finished film.
order: 1
---

Start is the first page Tokigami opens on, and the one the house button and the **Start** tab in
the top bar take you back to. It has three parts, top to bottom: a box to drop footage on, your
recent films, and the steps of making a film.

![The Start page with no films yet](img/start.jpg)

## The drop box

Drag footage from your file manager onto the box and Tokigami starts a new film with it. With a
film already open, the box says "drop footage here to add it to the open film" and adds it there
instead.

Under the box are four ways in. Each has a key, and the key works while Start is open:

| Key | What it does |
|---|---|
| <kbd>i</kbd> | **new film from footage**: opens [quick import](/manual/import). What you pick goes into a new film, and the page turns to Edit. With a film open it reads **add footage** and adds to that film. |
| <kbd>n</kbd> | **new film**: asks for the film's name, a place (`Videos/Tokigami` the first time, then the last place you used) and, if you like, a script. It makes the film's own folder in that place, with its folders inside, and opens an empty film. See [Saving: the film's folder](/manual/saving#the-films-folder). |
| <kbd>o</kbd> | **open a film**: a picker of the films it can find. Type to narrow the list, <kbd>Enter</kbd> opens. |
| <kbd>p</kbd> | **from premiere**: the same picker, showing only Premiere projects (`.prproj`). The one you pick opens as a new film. See [Bring footage in](/manual/import#premiere-projects). |

## Recent films

The films you opened last, newest first, each with a picture from the film, when you last had it
open and its folder. A click opens one. With no films yet it says so, and points you at the box.

## From voice-over to finished film

The row under the recent films folds open to show the making of a film as steps. <kbd>m</kbd> or a
click opens and folds it, and Tokigami remembers which you chose. Until you choose, it is open for
someone with no films yet and folded for everyone else.

Each step is a tile: what it does, how it stands on your machine, and one thing to do, on the keys
<kbd>1</kbd> to <kbd>5</kbd>.

| Key | Step | What it needs |
|---|---|---|
| <kbd>1</kbd> | **record**: reads your script to you, a line at a time, and records each take. [How](/manual/record) | a film and a microphone |
| <kbd>2</kbd> | **vo cut**: turns the raw takes into one clean voice-over. [How](/vo-cut) | the free `vocut` add-on, run by your coding agent |
| <kbd>3</kbd> | **rough cut**: lays your footage against the voice-over. [How](/rough-cut) | the free `roughcut` add-on, run by Claude Code |
| <kbd>4</kbd> | **edit · color · export**: the editor itself. This manual. | a film |
| <kbd>5</kbd> | **the agent, beside every step**: your coding agent works in the open film. [How](/agents) | a coding agent, if you want one |

The state under each tile is plain: **ready**, **needs a film**, **with your agent**, **not
installed**. A tile that needs something offers it: **new film**, or **install**. Install runs in
a terminal you can see and waits for your <kbd>Enter</kbd>; nothing is installed behind your back.
**learn more** at the top of each tile opens its page here.

VO cut and rough cut run through a coding agent, so their action is **show how**. It opens a card
under the tiles: the folders Tokigami made for the film, the one line that lets the agent reach
the open window, and the prompts to paste, each with a copy button. <kbd>Esc</kbd> closes it.

You never need the add-ons or an agent to cut, grade and export a film. Step 4 is the whole editor.

## Getting around from here

- **Edit**, **Color** and **Export** in the top bar are the other pages. The house button, left of
  them, comes back to Start.
- The bottom left corner says which version you run, and where Tokigami comes from.
- The bottom line of the window is the status bar. It tells you what just happened, in words.
