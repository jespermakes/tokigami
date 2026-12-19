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
else: no shell, no writing files, no web. Every command it runs is a step you can undo with
`Ctrl+Z`.

![The agent panel, with six ready requests to start from](../manual/img/workflow-agent-panel.png)

An empty panel offers six ready requests, each one a job editors hate doing by hand: close the
gaps, dissolve every cut, level the voice-over, duck the music, fill the frame, fix flash frames.
A click puts the request in the line below, and you send it as it is or change it first.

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
| `~/films/my-film/2-sound/vo/raw/` | your voice-over takes, a folder per chapter, one WAV per take |
| `~/films/my-film/footage/` | your footage, for the rough cut (or tell the agent where it is) |
| `~/films/my-film/vocut/` | the VO cut's result |
| `~/films/my-film/roughcut/` | the rough cut's working folder and its result |
| `~/.local/share/tokigami/` | Tokigami's own settings, autosave and crash recovery |
| `~/.local/share/tokigami/addons/` | the VO cut and rough cut tools, when your agent sets them up |
| `~/.local/lib/tokigami/` | the program itself |
| `~/.cache/tokigami/` | picture caches. Safe to delete. |

(`hyprcut` was Tokigami's working name. The folders kept it.)

## How the agent reaches the open editor

Once per machine, tell your agent where Tokigami is. Tokigami comes with a small command line tool,
`tokigami-cli`, and `tokigami-cli mcp` is the door your agent talks through. For Claude Code:

```bash
claude mcp add --scope user tokigami -- ~/.local/bin/tokigami-cli mcp
```

For Codex:

```bash
codex mcp add tokigami -- ~/.local/bin/tokigami-cli mcp
```

Through that door the agent can list Tokigami's commands, run them (each one a step you can undo),
look at the film and import files. It's how the cut gets onto your timeline.

If the agent can't reach the open window, the prompts tell it to say so and give you the file's
full path instead. Then you drop that file on Tokigami, or use **File › Import**, and it comes in
the same way.

### `agent_folders`

One of the tools behind that door is `agent_folders`. It answers which folder Tokigami reads files
from for agents and which it saves into. It also answers `"confined": false`, which means what it
says: Tokigami doesn't yet stop an agent from using other folders. That's why every prompt on
these pages names the exact folders to use and says to change nothing else. Read what your agent
plans before you let it run.

## Good to know

- **Undo.** Every command an agent runs in Tokigami is one undo step. A request that takes ten
  commands takes ten `Ctrl+Z`.
- **Your work is safe from it.** The VO cut and the rough cut always land as a new sequence. The
  prompts tell the agent never to change a sequence you made.
- **Leave it notes.** Press `Shift+N` on the timeline and write what you want changed at that
  moment. The agent reads your notes in the cut sheet, answers each one and marks it done, and you
  undo any answer you don't like: [Notes for the agent](/manual/notes).
- **It's optional.** Cutting, grading and exporting need no agent and no account.
- **The film file is made for agents.** An agent can read a film as a short cut sheet, cut it by
  editing numbers and check it before it saves: [a film file made for agents](/film-format).
