---
title: Automation
description: Every action in Tokigami is a command you can run from the shell, from a script, or from an agent.
order: 95
---

Every menu item, button and key in Tokigami runs a named command: `timeline.razor`,
`hyprcut.fixSound`, `file.exportMedia`. The window is one way to run them. The command line is
another. An agent is a third. All three do the same thing to the film, with the same undo.

The command line tool is `tokigami-cli`. The installer puts it beside `tokigami`.

## Find a command

```bash
tokigami-cli commands               # every command: id, name, key, params
tokigami-cli commands fit           # only the ones that match "fit"
tokigami-cli describe hyprcut.fixSound
```

A menu item's command is the easiest to guess from its name: **Fix sound** is `hyprcut.fixSound`,
**Add Marker** is `markers.add`.

## Run one on a film

Without a window, on a film that is not open in the editor:

```bash
tokigami-cli --project my-film.tokigami --save exec timeline.razor seconds=3.5
tokigami-cli --project my-film.tokigami --save exec hyprcut.fixSound
tokigami-cli --project my-film.tokigami inspect sequence
```

`--save` writes the film back when done; `--save-as other.tokigami` writes a new one and leaves the
original alone. Without either, nothing is saved: handy for trying. An older `.fcproj` film works the same way, and
`--save` keeps it a `.fcproj`.

Parameters go as `key=value` (numbers, `true`, lists and objects are read as JSON) or as one JSON
object: `exec markers.add '{"seconds":4,"name":"look here"}'`. Times are in seconds, frames or
timecode for most commands; inside, Tokigami counts 254 016 000 000 ticks a second.

Never run a command with `--save` on a film that is open in the editor. The editor does not see
the change, and its next save writes over it.

## A script of commands

One command per line, as JSON. Lines starting with `#` are comments.

```text
# cut at 2 s and 6 s, then mark the middle
{"id":"timeline.razor","params":{"seconds":2}}
{"id":"timeline.razor","params":{"seconds":6}}
{"id":"markers.add","params":{"seconds":4,"name":"look here"}}
```

```bash
tokigami-cli --project my-film.tokigami --save-as my-film-cut.tokigami run cuts.jsonl
```

A script stops at the first failing line and then saves nothing. `--keep-going` reports the failure
and goes on. An export line waits for its file before the next line runs.

## Export, render, probe

```bash
tokigami-cli --project my-film.tokigami export my-film.mp4 --range entire
tokigami-cli --project my-film.tokigami render --seconds 12 --out frame.png
tokigami-cli probe clip.mp4
```

`export` takes a preset (`--preset "YouTube 1080p Full HD"`; list them with
`tokigami-cli export --list-presets`) or a format guessed from the file name, and waits for the
file. `render` writes one frame as a picture. `probe` tells what is in a media file. See
[Export](/manual/export) for what the settings mean.

## Answers and exit codes

Every answer is JSON (`--compact` puts it on one line), so a script can read it. The exit code says
how it went: 0 done, 1 a command failed (or an export hit missing media), 2 the command line itself
was wrong.

## Drive the open editor

The editor can listen for commands on a local port, so a script or an agent works in the window
you are looking at. Each command is then one undo step for you, as if you had pressed the key.

```bash
export FILMCRAFT_CONTROL_TOKEN="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
tokigami --control 9886 &
tokigami-cli --bridge 127.0.0.1:9886 exec markers.add seconds=10
```

The port listens on this machine only, and only to a client with the same 64-character token. Keep
the token to yourself.

To let Claude or another agent cut with you, through the same commands: [Agents](/agents).
