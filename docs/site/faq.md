---
title: FAQ
description: Is it free, why not another editor, do I need an AI, does it phone home, Mac and Windows, formats, the name, and Close versus Close Project.
order: 60
---

# Questions people ask

## Is it free?

Yes. Tokigami is open source, licensed MIT or Apache-2.0, your choice. No account, no subscription,
no watermark, nothing to unlock. The VO cut and rough cut add-ons are free too. The only thing that
can cost money is a coding agent, if you choose to use one: that costs what your agent costs.

## Why another editor?

Use whatever lets you tell your story. Tokigami's maker cut his films in Premiere Pro on Windows,
and when he moved to Omarchy, Premiere couldn't come along. Kdenlive was too slow for him, and the
open source editor Tokigami grew out of wasn't close enough to what he needed, so he forked it and
kept building. The longer story is on the [about](/about) page.

On his own test film, the engine Tokigami is built on played every cut with no dropped frame,
where Kdenlive held for over half a second at each one.

Tokigami contains no code from Kdenlive or any other GPL project, and it can't open Kdenlive
project files.

## Do I need an AI?

No. The editor is complete on its own: you can cut, grade and export a film without an agent, an
account or the add-ons. Everything is on the keyboard.

If you have a coding agent (Claude Code, Codex, Gemini CLI, Qwen Code or opencode), the agent panel (Ctrl+J) lets
it work in your open film through the editor's own commands, one undo step per change, with no
shell. The rough cut add-on uses one too. The tiles that need something say what, and never
pretend to work when they don't.

Agents get in only when you let them: the first time, click **agent not connected** in the agent
panel, or press `Ctrl+Shift+J`, and [connect an agent](/agents#connect-an-agent) in a minute.

## Does it phone home?

No. Tokigami has no telemetry and does not check for updates by itself. Your footage never leaves
your machine because of it.

The network gets used only when you ask for it:

- the install script asks GitHub for the newest release, and downloads it;
- the Help menu opens pages of this site in your browser;
- transcription needs a speech model the first time: Tokigami asks you first, says how big it is,
  where it comes from and under what licence, and then downloads it. The audio stays on your
  machine;
- a coding agent you start in the agent panel talks to its own service, the way it always does.

## Mac and Windows?

Not macOS or Windows itself. Tokigami is built for Omarchy, on x86_64 and aarch64. An Apple Silicon
Mac can run it under Asahi Linux, with the aarch64 build.

The engine underneath also runs on macOS and Windows, so a port is possible. A Mac user who writes
code has offered to try one; that is an experiment, not a promise. There is no Windows plan. Older
MacBooks running Omarchy are Linux machines, and Tokigami is meant to run on those. See the
[roadmap](/roadmap).

## What formats does it open?

- **Video containers:** MP4 and MOV, Matroska and WebM, MXF, MPEG-TS and MPEG-PS, Ogg and AVI.
- **Timelines from other editors:** FCPXML, FCP7 XML, OTIO, EDL and AAF, in and out. Premiere Pro
  project files open too, in a first version.
- **Not yet:** interlaced and 4:4:4 camera footage needs hardware decoding, which is only partly
  there. Kdenlive projects don't open.
- **Export:** presets for YouTube 4K, YouTube 1080p and vertical shorts, and your own settings.

Tokigami saves films as `.tokigami` files, laid out so a person or an agent can read them
([a film file made for agents](/film-format)). Older `.fcproj` films open and save as they were.

If a file of yours doesn't open, that is a bug report we want ([feedback](/feedback)). Say what
camera made it.

## Why "Tokigami"?

時紙, *toki* (time) and *kami* (paper), built like origami, folded paper. Time paper: the paper you
fold time on. Editing folds a film so the parts that matter touch, and every fold can be opened
again. More on the [about](/about) page.

It is said *toh-kee-gah-mee*. Not *Tsukigami*, which means moon god.

## Close or Close Project?

Two different things in the File menu:

- **Close** (Ctrl+W) closes the timeline you are looking at. The film stays open, with its other
  timelines and all its media.
- **Close Project** (Ctrl+Shift+W) closes the whole film.

If you want to stop working on a film, Close Project is the one.

## Something broke. Where do I say so?

Help ▸ Report a Problem in the editor, or see [feedback](/feedback).
