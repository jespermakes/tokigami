---
title: Roadmap
description: What works in Tokigami now, what comes next, and what comes later. No dates we can't stand behind.
order: 40
---

# Roadmap

What works now, what is next, and what is later. There are no dates on this page on purpose: a
date we can't keep is worse than none. When something lands, it moves up.

## Works now

This is what the first release, v0.1.0, carries. It came out on 19 December 2026, from
[GitHub](https://github.com/jespermakes/tokigami/releases/latest). It is an alpha, cut in every
week.

- **The editor.** Cut, grade, mix and export a film, all from the keyboard. Export presets for
  YouTube 4K, YouTube 1080p and vertical shorts.
- **The Tokigami look.** Its own granite theme, or your Omarchy theme, followed live. One typeface.
- **Never lose the work.** Autosave, recovery after a crash, one undo step per action.
- **The Start page.** Drop footage on it to start a film, open a recent film from its picture, and
  see the making of a film as steps, each saying plainly whether it is ready on your machine.
- **Record.** A teleprompter that reads your script line by line and records the voice-over. Every
  take is kept.
- **The agent panel** (Ctrl+J). Your coding agent edits the open film through the editor's own
  commands, with no shell. A whole request is one undo step. Pick one of five: Claude Code, Codex, Gemini
  CLI, Qwen Code or opencode. Claude Code and Codex are tested with a real model; the other three
  are built in and tested only against stand-ins so far.
- **Every action is a command.** Everything you can click, a script or an agent can run too.
- **Kits, sorting media into bins, music fit** (a music clip ends when the film ends), the colour
  page and many small editing changes.
- **Timelines in and out** through the usual exchange formats (FCPXML, FCP7 XML, OTIO, EDL, AAF),
  and a first version of opening Premiere Pro project files.
- **The rough cut, live on the timeline.** A long rough cut shows up chapter by chapter while it
  runs, drafts first, with a strip that counts the chapters and gives the time left as a range:
  [Watch it land](/rough-cut#watch-it-land).
- **Notes at the playhead.** `Shift+N` leaves a note on the timeline, and an agent reads it,
  answers it and marks it done. `Alt+N` walks the open notes, `Ctrl+Shift+N` sends them all to the
  agent at once: [Notes for the agent](/manual/notes).
- **The agent's edit waits for you.** When the agent is done, what it did lies over the clips as
  outlines, and `Alt+A` keeps it or `Alt+R` throws it away:
  [its edit waits for you](/agents#its-edit-waits-for-you). On by default.
- **Alternative takes.** An agent can leave a clip its second choices, and `Alt+T` swaps the next
  one in without moving anything after it: [alternative takes](/film-format#alternative-takes).
- **Smaller views for agents.** The cut sheet around one note, and what changed between two cut
  sheets: [two smaller views](/film-format#two-smaller-views).
- **Opening a big film.** A film made by importing reads its file once and asks the drives nothing
  on the screen's time. On a test film of 2,084 clips from 754 files, on a drive slowed on purpose,
  the timeline came up in about 4 seconds instead of 22, and the longest frozen frame went from
  20 seconds to under a tenth of one.
- **Smoother drawing on big timelines.** The screen-reader tree is built only while something reads
  it. On that same film, 95 frames in 100 now take 12 ms or less, where they took 20.

Known gaps in v0.1.0:

- The aarch64 build has run on Asahi's kernel in a virtual machine, not yet on a real Apple Silicon Mac.
- The VO cut and rough cut add-ons are public
  ([tokigami-vocut](https://github.com/jespermakes/tokigami-vocut),
  [tokigami-roughcut](https://github.com/jespermakes/tokigami-roughcut)), but have no release of
  their own yet. Your agent sets them up from their main branch, and they need an agent to run.

## Next

The work right after the first release.

- **The AUR package**, `tokigami-bin`.
- **Releases of the VO cut and rough cut add-ons** of their own, so your agent sets up a tested
  version, not whatever their main branch holds that day.
- **The VO cut page in the editor.** Drop the script and the takes, start the job, and the cut
  lands as a new sequence in your film, without overwriting anything.
- **Live Start tiles.** With a film open, each step shows where that film stands: takes recorded,
  VO cut done, rough cut laid. Start becomes the film's own to-do list.
- **Gemini CLI, Qwen Code and opencode tested with a real model,** not only against stand-ins.
- **Our own automatic checks** on every change to the public code.

## Later

Directions, not promises.

- **The film arrives half cut.** The voice-over cut and the rough cut land in the editor with the
  reasons attached: why a clip is there, and its second choice one key away.
- **Corrections become lessons.** What you change in a machine-made cut goes back to the tools, so
  the next rough cut is closer.
- **A safe way for the agent to measure sound,** so "lower the loud clips" works without a shell.
- **Faster opening of very long films** on slow drives.
- **Small machines.** Tokigami should run without hiccups on a modest laptop, not only on a big
  desktop.
- **A package in Omarchy's own repository,** once enough people use it and it has earned it. That
  is for the Omarchy team to decide, not us.

## Mac and Windows

- **macOS:** there is no macOS build. A Mac user who writes code has offered to test it and maybe
  port it. That is an experiment, not a plan with a date. Nothing to download.
- **Older MacBooks running Omarchy** are Linux machines, and they are on the list of machines
  Tokigami gets tested on.
- **Windows:** not planned.

## Where the details live

`CHANGELOG.md` in the [repository](https://github.com/jespermakes/tokigami) lists what each
release changed. Ideas and bugs go to [feedback](/feedback).
