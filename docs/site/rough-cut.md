---
title: How to set up rough cut
description: Rough cut lays your footage against the voice-over, a first cut to start from. Claude Code picks the pictures, chapter by chapter, and puts each chapter on your timeline.
order: 30
---

# Rough cut

You have a script, a voice-over and a drive full of footage. Rough cut lays the footage against the
voice-over: which clip, which seconds, under which line. It's a first cut to start from, not a
finished film. You still make the film; it saves you the first, slowest pass.

The tool is called `roughcut`. It doesn't run inside Tokigami. Claude Code chooses the pictures
with you, chapter by chapter, `roughcut` lays them out and checks them, and the result lands on
your timeline. The [agents page](/agents) explains the idea in thirty seconds.

Your footage is only ever read. Nothing is copied or changed.

## What you need

- **Claude Code.** The picture choices are made by Claude Code, working by a kit of rules written
  for it. Other agents may manage, but nobody has tried. The [agents page](/agents) says how to
  install it.
- **The script**, in the film's `script` folder. `## 1. Chapter title` starts a chapter, plain
  paragraphs are voice-over lines, `[notes in brackets]` are notes for the edit.
- **The voice-over takes**, from [Record](/manual/record) or your own. Rough cut uses
  [VO cut](/vo-cut) for the voice-over, and sets it up if it isn't there yet.
- **The footage**, in the film's `footage` folder, or wherever it is. The agent asks you if the
  folder is empty.
- **Time and some money.** It runs on your Claude plan. In a test, one 28-second chapter took 28
  minutes and cost USD 6.71 at list price, the voice-over cut included. A whole long film costs a
  lot more. Start with one chapter and watch what it uses.

**Where roughcut comes from:** [github.com/jespermakes/tokigami-roughcut](https://github.com/jespermakes/tokigami-roughcut),
free, like Tokigami. Your agent fetches it from there when it sets it up.

## The four steps

### 1. Here are your folders

`~/films/my-film` stands for wherever you saved your film.

| what | folder |
|---|---|
| the script | `~/films/my-film/script` |
| your takes | `~/films/my-film/sound/vo/raw` |
| your footage | `~/films/my-film/footage` |
| the rough cut | `~/films/my-film/exports/rough-cut` |
| roughcut itself | `~/.local/share/tokigami/addons/roughcut/repo` |

### 2. Once per machine: tell Claude Code where Tokigami is

```bash
claude mcp add --scope user tokigami -- ~/.local/bin/tokigami-cli mcp
```

Skip this if you did it for [VO cut](/vo-cut).

### 3. Open Claude Code in the film's folder

```bash
cd ~/films/my-film && claude
```

### 4. Paste the prompts

One at a time. Put your own folders in place of `~/films/my-film`.

**Set up roughcut** (once per machine):

> Set up roughcut for Tokigami. Clone release v0.1.0 of https://github.com/jespermakes/tokigami-roughcut into ~/.local/share/tokigami/addons/roughcut/repo (git clone --depth 1 --branch v0.1.0), then check that git -C ~/.local/share/tokigami/addons/roughcut/repo rev-parse HEAD prints b0a750625faac26fa05805c29f66be28f8beead1. If it prints anything else, stop and tell me, and run nothing from that folder. If it matches, run its bin/setup, as its README says. It needs vocut: use the one in ~/.local/share/tokigami/addons/vocut/repo, and if it is not there, set vocut up there first the same way, release v0.1.0 of https://github.com/jespermakes/tokigami-vocut, commit 474d005e3fa46b6002b20521ccc81cef28a4eb99. On Omarchy or Arch ask me before anything needs sudo. Keep roughcut itself in that folder. These are the releases this Tokigami was checked with: take newer ones only when I name them.
> ~/.local/share/tokigami/addons/roughcut/repo and run its bin/setup, as its README says. It needs
> vocut: use the one in ~/.local/share/tokigami/addons/vocut/repo, and if it is not there, set vocut
> up there first from https://github.com/jespermakes/tokigami-vocut. On Omarchy or Arch ask me
> before anything needs sudo. Keep roughcut itself in that folder.

**Make a rough cut** (every film):

> Make a rough cut of my film with roughcut (~/.local/share/tokigami/addons/roughcut/repo; set it up
> first if it is not there). Make its film room at ~/films/my-film/exports/rough-cut with its
> bin/film-room: the footage is in ~/films/my-film/footage (if that folder is empty, ask me where
> my footage is), the script is in ~/films/my-film/script, the takes are in
> ~/films/my-film/sound/vo/raw. Then work in the film room by its CLAUDE.md and its rough-cut
> skill: start the film, chapter 1 only, and ask me the brief questions first. When chapter 1 is
> cut, build its timeline. Then put it on my timeline: import it from where it is into the film
> open in Tokigami as a new sequence, through the tokigami MCP server, and tell me the sequence's
> name. Never change a sequence I made. If you can't reach Tokigami, tell me the file's full path
> and I'll drop it on Tokigami myself.

## What happens then

1. **The brief.** It asks you a few questions first: what the film is, the pace, what must never
   be on screen. Your answers go in a brief it works from.
2. **The voice-over.** It cuts your takes with VO cut, if that isn't done yet.
3. **The footage.** It catalogs your clips and looks at them before it picks anything.
4. **Chapter 1.** It picks the pictures, lays them out, checks the cut and shows you a preview,
   with each clip's name and time burned in, so you can say "swap C0012 at 01:23".
5. **It lands on your timeline** as a new sequence. Then you give notes, or tell it to go on with
   the next chapter. <kbd>Shift</kbd>+<kbd>N</kbd> leaves a note right on the timeline
   ([Notes for the agent](/manual/notes)). A longer run shows up on the timeline while it works: see
   [Watch it land](#watch-it-land).

The sequence it lands has the pictures on Video 1, cutaways on Video 2, the clips' own sound
levelled on Audio 1 and 2, and the voice-over on Audio 3, with chapter markers. It points at your
footage where it lies.

## Watch it land

A rough cut of a whole film runs for hours, often through the night. Tokigami shows it arriving on
the timeline while it runs, so you can sit down with a coffee in the morning, or look in at
midnight, and see how far it got.

![A rough cut landing live on a test film: the timeline on the agent's sequence, a gap where chapter 2 hasn't landed yet, and the strip saying 3 of 7 final, 1 draft, chapter 5 in review, about 2 min to 3 min left](../manual/img/rough-cut-live.png)

(A test run, played by a script in minutes instead of a night.)

- **The timeline switches to it once.** When the first chapter lands, the timeline opens a new
  sequence, `rough cut (agent)`. After that it leaves you where you are, so you can go back to
  your own sequence and keep working while the rest lands.
- **Drafts first, then the finished chapter.** A chapter shows up as a draft as soon as its first
  cut is laid out. When it has been checked and fixed, the finished chapter replaces the draft in
  the same place.
- **Every chapter in its own place.** Chapters finish out of order, because several are cut side
  by side. Each one lands where it belongs in the film, and a chapter that isn't there yet keeps
  its space open.
- **The strip in the corner.** Bottom left, one box per chapter: filled when it's finished,
  outlined for a draft, the first letter of the stage it's in while it works (C for cut, R for
  review, F for fix), a red frame when something went wrong. Above the boxes the count and the
  stage in words, below them how long it has run, the time left and which folder it follows.
- **Time left is a range.** Chapters take very different times, so it shows nothing until the
  first chapter is finished, then something like "about 20 min to 45 min left", worked out from
  the fastest and the slowest chapter so far. It's an honest guess, not a promise.
- **A failed step doesn't stop the night.** If fixing one chapter fails, the strip says so in red,
  that chapter keeps its draft, and the rest goes on.

Each landing is one undo step, named after its chapter ("Agent: Chapter 3 draft"). Your own
sequences are never touched. Footage the film doesn't hold yet is read in the background and
brought in a few files at a time, so the window never waits on a drive.

**It costs next to nothing.** Tokigami never asks the agent anything to show this. The rough cut
writes a small status file and one file per chapter into its folder (`~/films/my-film/exports/rough-cut`)
as it goes, and Tokigami only reads those. Writing a status line is one short command for an agent
that is running anyway, so the run costs about what it did before, and the picture keeps coming
even while the agent is busy thinking.

Good to know:

- **Your own edits on the agent's sequence.** If you trim a chapter there and that same chapter
  lands again later (its finished cut after its draft), your trims on it go. Other chapters only
  move. Cut on a copy, or wait for the chapter to be finished.
- **Restarting Tokigami in the middle of a run** makes a second `rough cut (agent)` sequence. The
  first one stays as it was.
- **A very long film** can make the window stutter for a moment while new footage comes in. In
  the lab, with the chapter files of a real hour-long rough cut (13 chapters, about 2,000 clips),
  the longest hitch was 55 ms, about a twentieth of a second, and none reached a tenth. An
  ordinary edit makes none, and getting the landing down to that is the next job.
- **Undo between two landings** can, rarely, leave a stray clip or an empty gap behind on the
  agent's sequence when the next chapter lands. Check the spot, or undo after the run is done.
- **Switch it off** by starting Tokigami with `HYPRCUT_LIVE=off`. It does nothing until a rough
  cut starts in the film's folder anyway.

## Your taste

The kit holds no taste of its own. It works from the brief you make together, and from a style
file it keeps for you: when you tell it what you like or never want, it offers to add a line, so
the next film starts from it. It never adds one you didn't give.

## No voice-over yet?

Rough cut can read the script with a stock text-to-speech voice first, so the cut has its timing,
and swap in your real voice-over later. Ask the agent for a scratch voice. It's an extra download
of about 350 MB.

## When it goes wrong

- **The agent can't reach Tokigami.** Check that Tokigami is open and that you ran the line in
  step 2. The prompt tells it to give you the file's path instead, so you can bring it in with
  **File › Import**.
- **It picked the wrong shot.** Tell it, with the clip name and time from the preview. That's what
  they're for.
- **It's getting expensive.** Stop after the chapter you're on. Every finished chapter stays on
  your timeline.
