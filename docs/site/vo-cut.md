---
title: How to set up VO cut
description: VO cut turns your raw voice-over takes into one clean voice-over on your timeline. Your own coding agent sets it up and runs it; here are the prompts to paste.
order: 20
---

# VO cut

You read the script two or more times, and read lines again when you stumble. VO cut listens to
every take, finds every reading of every line, picks the best one, drops the stumbles and false
starts, and shortens the long pauses. What you get is one clean voice-over on your timeline.

It runs on your own computer, on the CPU. No cloud, no account.

The tool is called `vocut`. It doesn't run inside Tokigami: your coding agent sets it up and runs
it, and then puts the result on your timeline. If that sounds like a lot, it's four steps, and the
[agents page](/agents) explains the idea in thirty seconds.

## What you need

- **Takes.** The easiest way is [Record](/manual/record), which saves every take in the film's
  folder. Takes you recorded elsewhere work too: WAV, AIFF, FLAC, MP3 or M4A files, or folders of
  them.
- **The script**, as plain text or markdown, in the film's `script` folder.
- **A coding agent** on this computer: Claude Code or Codex. The [agents page](/agents) says how to
  install one.
- **About a gigabyte of space.** vocut's speech models are about 700 MB, and they're downloaded
  once. It also needs `uv` and `ffmpeg`, which the agent asks to install with `pacman`.

**Where vocut comes from:** [github.com/jespermakes/tokigami-vocut](https://github.com/jespermakes/tokigami-vocut),
free, like Tokigami. Your agent fetches it from there when it sets it up.

## The four steps

### 1. Here are your folders

`~/films/my-film` stands for wherever you saved your film.

| what | folder |
|---|---|
| the script | `~/films/my-film/script` |
| your takes | `~/films/my-film/sound/vo/raw` |
| the VO cut | `~/films/my-film/sound/vo/cut` |
| vocut itself | `~/.local/share/tokigami/addons/vocut/repo` |

### 2. Once per machine: tell your agent where Tokigami is

This lets the agent put the cut on your timeline. For Claude Code:

```bash
claude mcp add --scope user tokigami -- ~/.local/bin/tokigami-cli mcp
```

For Codex:

```bash
codex mcp add tokigami -- ~/.local/bin/tokigami-cli mcp
```

### 3. Open your agent in the film's folder

```bash
cd ~/films/my-film && claude
```

(or `codex`)

### 4. Paste the prompts

One at a time, and answer what it asks. Put your own folders in place of `~/films/my-film`.

**Set up vocut** (once per machine):

> Set up vocut for Tokigami. Clone release v0.1.0 of https://github.com/jespermakes/tokigami-vocut into ~/.local/share/tokigami/addons/vocut/repo (git clone --depth 1 --branch v0.1.0), then check that git -C ~/.local/share/tokigami/addons/vocut/repo rev-parse HEAD prints 474d005e3fa46b6002b20521ccc81cef28a4eb99. If it prints anything else, stop and tell me, and run nothing from that folder. If it matches, run its bin/setup, as its README says. On Omarchy or Arch the packages it needs are uv and ffmpeg from pacman: ask me before anything needs sudo. Then run it once on its own example (examples/synthetic) to check it works. Keep vocut itself in that folder; its models and caches can go where its setup puts them. v0.1.0 is the release this Tokigami was checked with: take a newer one only when I name it.
> and run its bin/setup, as its README says. On Omarchy or Arch the packages it needs are uv and
> ffmpeg from pacman: ask me before anything needs sudo. Then run it once on its own example
> (examples/synthetic) to check it works. Keep vocut itself in that folder; its models and caches
> can go where its setup puts them.

**Make a VO cut** (every film):

> Make a VO cut of my takes with vocut (~/.local/share/tokigami/addons/vocut/repo; if it is not set
> up there yet, set it up first from https://github.com/jespermakes/tokigami-vocut). The script is in ~/films/my-film/script,
> the takes are in ~/films/my-film/sound/vo/raw (one WAV per take, a folder per chapter). Write
> the result to ~/films/my-film/sound/vo/cut. Then put it on my timeline: import it from where it is into
> the film open in Tokigami as a new sequence, through the tokigami MCP server, and tell me the
> sequence's name. Never change a sequence I made. If you can't reach Tokigami, tell me the file's
> full path and I'll drop it on Tokigami myself.

## What lands on your timeline

A new sequence with the cut voice-over on Audio 1. It points at your own takes, so nothing is
baked in: every clip is a piece of a real take, and you can trim it, slip it or swap it like any
other clip. When two readings of a line were close, the one that lost sits on Audio 2, so you can
try it instead. vocut marks those clips as switched off; play it once, and if you hear both, mute
Audio 2.

![A VO cut on the timeline: the cut on Audio 1, a close call on Audio 2](../manual/img/workflow-vocut-landed.png)

This picture is vocut's own made-up example (two takes of a short test script), brought into
Tokigami.

In `~/films/my-film/sound/vo/cut` you also get:

- `vo.wav`, the cut as one file (48 kHz, 24 bit),
- `vo.xml`, the same cut as a timeline file. That's what lands in Tokigami.
- `listen.html`, a page with every line of the script, the reading it picked and the others, so
  you can hear why.

## Without an agent

vocut is an ordinary program, and the agent only saves you the typing. Once it's set up you can
run it yourself:

```bash
cd ~/.local/share/tokigami/addons/vocut/repo
bin/vocut run --script ~/films/my-film/script/my-film-script.md --takes ~/films/my-film/sound/vo/raw --out ~/films/my-film/sound/vo/cut
```

Then bring `~/films/my-film/sound/vo/cut/vo.xml` into Tokigami with **File › Import**, or drop it on the
window.

## When it goes wrong

- **The agent can't reach Tokigami.** Check that Tokigami is open and that you ran the line in
  step 2. The prompt tells the agent to give you the file's path instead, so you can import it
  yourself.
- **The setup fails.** Show the agent the error and ask it to explain each command before it runs
  it. vocut's own README and HANDOVER (in its folder) are written so an agent can follow them.
- **A line didn't come out right.** Read it again in [Record](/manual/record) (the chapter card
  lists every line) and ask for the cut again. Each import is a new sequence, so the first cut
  stays as it was.
