---
title: How to cut with your own agent
description: Tokigami makes its folders on your drive, you point your coding agent at them, and the agent does the VO cut and the rough cut and puts them on your timeline.
order: 10
---

# Cut with your own agent

It's simpler than it sounds. Tokigami makes its folders on your drive. You point your own coding
agent at them. The agent does the VO cut and the rough cut, and puts the result on your timeline.

1. **Here are your folders.** Every film has its own folder, and Tokigami keeps it in order: the
   script, your voice-over takes, your footage, and a place for each result.
2. **Open your agent there.** In a terminal, in the film's folder: `cd ~/films/my-film && claude`
   (or `codex`, or whichever agent you use).
3. **Ask for a cut.** Paste a prompt: "make a VO cut of my takes", or "make a rough cut of
   chapter 1". The prompts are on the [VO cut](/vo-cut) and [rough cut](/rough-cut) pages, ready to
   paste.
4. **It lands on your timeline** as a new sequence, pointing at your own files. Nothing of yours
   is changed or copied.

That's it. The agent is the one doing the work, on your machine, with your account. Tokigami
doesn't need an account, doesn't send anything anywhere, and works fine without an agent at all.
The agent is for the jobs nobody wants to do by hand.

## Two ways an agent works with Tokigami

**The agent panel, inside Tokigami.** Press `Ctrl+J` (or the robot in the top bar) and say what
you want done to the open film: "close the gaps", "duck the music under the voice-over". The agent
does it in the film while you watch. It can run Tokigami's commands and read files, and nothing
else: no shell, no writing files, no web. The whole request is one step you can undo with
`Ctrl+Z`.

![The agent panel, with six ready requests to start from](../manual/img/workflow-agent-panel.png)

An empty panel offers six ready requests, each one a job editors hate doing by hand: close the
gaps, dissolve every cut, level the voice-over, duck the music, fill the frame, fix flash frames.
A click puts the request in the line below, and you send it as it is or change it first.

### Its edit waits for you

The agent's edits show on the timeline while it works, so you can watch. When it is done, the film
goes back to how it was before you asked, and what the agent did lies over the clips as outlines,
with a band across the top of the timeline that counts it: "2 added, 1 removed, 3 trimmed".

| on the timeline | means |
|---|---|
| dashed outline, plus | a clip added |
| hatched, minus | a clip removed |
| dashed where it goes, dotted where it was, arrow | a clip moved |
| dashed at the new length, dotted at the old, double arrow | a clip trimmed |
| dotted outline, dot | a clip changed in place (effects, speed, gain, name) |
| dashed line through the track, cross | a cut |

- <kbd>Alt</kbd>+<kbd>A</kbd> (or **Accept** on the band) keeps it, as one undo step.
- <kbd>Alt</kbd>+<kbd>R</kbd> (or **Reject**) throws it away. The film is exactly what it was.
- If you edit, undo or open another film while it waits, the edit no longer fits the film you have.
  Tokigami drops it and says so in the panel and the status bar.
- A new request waits until you have kept or thrown away the last one.

It is on by default. `hyprcut.agent.previewMode {"on":false}` turns it off, and then the agent's
edit lands at once, still as one undo step. The keys change in **Edit ▸ Keyboard Shortcuts…** like
every other key.

### More keys for the agent

| key | does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>J</kbd> | opens and closes the agent panel |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>J</kbd> | opens the Connect an agent window ([below](#connect-an-agent)) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | sends every open [note](/manual/notes) to the agent as one request |
| <kbd>Alt</kbd>+<kbd>N</kbd>, <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | the playhead to the next or the previous open note |
| <kbd>Alt</kbd>+<kbd>T</kbd> | swaps the next alternative take into the clip, when an agent left some |

**Your agent in a terminal, for the VO cut and the rough cut.** These two jobs run real programs
(`vocut` and `roughcut`), so they need an agent that can run things, which the panel on purpose
can't. You start your agent in the film's folder, paste the prompt, and it runs the tool and then
hands the result to the open Tokigami. That's the four steps above.

## Which agents work

The agent panel knows these. Pick one in its menu at the top (`agent · model`).

| agent | install (best way first) | sign in |
|---|---|---|
| **Claude Code** | `omarchy-install-ai-cli claude`, or `curl -fsSL https://claude.ai/install.sh \| bash` | `claude` |
| **Codex** | `omarchy-install-ai-cli codex`, or `npm install -g @openai/codex` | `codex login` |
| **Gemini CLI** | `sudo pacman -S --needed gemini-cli`, or `npm install -g @google/gemini-cli` | `gemini` |
| **Qwen Code** | `omarchy-install-ai-cli qwen`, or `sudo pacman -S --needed qwen-code`, or `npm install -g @qwen-code/qwen-code@latest` | `qwen` |
| **opencode** | `omarchy-install-ai-cli opencode`, or `sudo pacman -S --needed opencode`, or `curl -fsSL https://opencode.ai/v2/install \| bash` | `opencode auth login` |

opencode's limits are read from its source code; it hasn't been tried with Tokigami yet.

For the terminal jobs:

- **VO cut**: Claude Code or Codex. Those are the two Tokigami looks for. Any agent that can run a
  shell command and follow a README should manage, but nobody has tried.
- **Rough cut**: Claude Code. The rough cut tool comes with a kit of rules written for it.

Each agent has its own account and its own price. That's between you and them.

### Installing one from Tokigami

You don't have to leave the editor. Open the agent panel and its menu: the agents that are not on
this computer are listed under "not on this computer", each with an **install** button.

![The agent menu with no agent installed: every one of them offers install](../manual/img/workflow-agent-picker.png)

**install** opens a terminal that shows you the exact command first and waits for `Enter`. Nothing
runs until you say so. When it's done, sign in with the command in the table, and the agent shows
up in the menu.

## Your folders

This is everything Tokigami keeps on your drive. `~/films/my-film` stands for wherever you saved
the film. The folders for a job's result are made when that job first needs them.

| folder | what's in it |
|---|---|
| `~/films/my-film/` | the film's folder, the *box*: your film file and everything below |
| `~/films/my-film/script/` | the script. [Record](/manual/record) copies or pastes it in here. |
| `~/films/my-film/sound/vo/raw/` | your voice-over takes, a folder per chapter, one WAV per take |
| `~/films/my-film/footage/` | your footage, for the rough cut (or tell the agent where it is) |
| `~/films/my-film/sound/vo/cut/` | the VO cut's result |
| `~/films/my-film/exports/rough-cut/` | the rough cut's working folder and its result |
| `~/.local/share/tokigami/` | Tokigami's own settings, autosave and crash recovery |
| `~/.local/share/tokigami/addons/` | the VO cut and rough cut tools, when your agent sets them up |
| `~/.local/lib/tokigami/` | the program itself |
| `~/.cache/tokigami/` | picture caches. Safe to delete. |

The settings files in `~/.local/share/tokigami/` are named `tokigami-…`; the agent you picked and
whether its edits wait for you (below) are in `tokigami-agent.json`.

<a id="how-the-agent-reaches-the-open-editor"></a>

## Connect an agent

Tokigami lets agents in only when you say so. Until then the agent panel says **agent not
connected**. Click those words, or press `Ctrl+Shift+J`, and a small window walks you through it:

![The Connect an agent window: turn agents on, then the line for each agent with a copy button](../manual/img/agent-connect.png)

1. **Let agents use Tokigami.** Press **Turn On**. It's the same switch as **Edit ▸ Preferences ▸
   AI Integrations… ▸ Let AI agents use this window**. Only you can flip it: an agent or a script
   can't let itself in. The agent panel works from here on.
2. **Add Tokigami to your agent, once per machine.** Only for an agent you start in a terminal,
   for the VO cut and the rough cut. The window shows the line for each agent, the ones on your
   computer first, with a **Copy** button. Paste it in a terminal. For Claude Code it is:

   ```bash
   claude mcp add --scope user tokigami -- tokigami-cli mcp
   ```

   For Codex:

   ```bash
   codex mcp add tokigami -- tokigami-cli mcp
   ```

3. **Ask your agent something about the open film.** The window closes by itself when the agent
   connects, and the status bar says **Agent connected**.

If the panel says **agent can't connect**, agents are let in but Tokigami could not open the
connection. The panel and the window say why and what to do. Most often another program has the
port: set **Control Port** to 0 in **AI Integrations** and Tokigami picks a free one.

If the panel says **no control door**, you have Tokigami v0.1.0. Its agent panel can't work in an
installed copy, whatever you turn on. Update to a newer version, or build `next` from source.

`tokigami-cli` is the small command line tool that comes with Tokigami (`~/.local/bin/tokigami-cli`;
the window gives its full path when it isn't on your `PATH`). `tokigami-cli mcp` is how your agent
talks to the open window. Through it the agent can list Tokigami's commands, run them (each one a
step you can undo), look at the film and import files. It's how the cut gets onto your timeline.

If the agent can't reach the open window, the prompts tell it to say so and give you the file's
full path instead. Then you drop that file on Tokigami, or use **File › Import**, and it comes in
the same way.

### `agent_folders`

One of the tools your agent gets is `agent_folders`. It answers which folder Tokigami reads files
from for agents and which it saves into. It also answers `"confined": false`, which means what it
says: Tokigami doesn't yet stop an agent from using other folders. That's why every prompt on
these pages names the exact folders to use and says to change nothing else. Read what your agent
plans before you let it run.

## Good to know

- **Undo.** A request in the agent panel is one undo step, named "Agent: " and your request, however
  many commands it took. Your own agent in a terminal is another matter: there every command it
  runs is a step of its own.
- **Your work is safe from it.** The VO cut and the rough cut always land as a new sequence. The
  prompts tell the agent never to change a sequence you made.
- **Leave it notes.** Press `Shift+N` on the timeline and write what you want changed at that
  moment. The agent reads your notes in the cut sheet, answers each one and marks it done, and you
  undo any answer you don't like: [Notes for the agent](/manual/notes).
- **It's optional.** Cutting, grading and exporting need no agent and no account.
- **The film file is made for agents.** An agent can read a film as a short cut sheet, cut it by
  editing numbers and check it before it saves: [a film file made for agents](/film-format).
