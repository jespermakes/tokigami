<p align="center">
  <img src="design/tokigami-logo/icons/png/256-apps-tokigami.png" width="128" height="128" alt="Tokigami: a red film frame with its corner folded">
</p>

<h1 align="center">Tokigami</h1>

<p align="center">A video editor for Omarchy. Made by Jesper Makes.</p>

---

I make woodworking films on YouTube, and Tokigami is the editor I cut them in now, on Omarchy. It
got me back to actually enjoying the edit. What you get here is the same program I use every day,
with my own folders and drives taken out.

The name is Japanese, 時 *toki* for time and 紙 *kami* for paper, so it's the paper I fold time on, a
bit like origami folds paper.

It's an alpha. I cut real films in it, so it saves my work all the time and it comes back after a
crash, but there are rough edges, and I'd really like to hear about the ones you find. That's the
whole point of putting it out now: I know how to use it, you don't yet, and I want to see where it
trips you up. How to tell me is at the bottom.

## What it does

Open it and the Start page shows the making of a film as five tiles. Each one says plainly whether
it is ready on your machine.

| tile | what it does | what it needs |
|---|---|---|
| **record** | Reads your script to you line by line, like a teleprompter, and records each line. Every take is checked and kept. | a microphone |
| **vo cut** | Turns the raw takes into one clean voice-over. | your agent, and the free `vocut` tool, which your agent sets up |
| **rough cut** | Lays your footage against the voice-over. A first cut to start from, not a finished film. | Claude Code, and the free `roughcut` tool, which it sets up |
| **edit · color · export** | The editor. Cut it, grade it, send it out. | nothing |
| **the agent** | Say what the film needs, and your coding agent does it in the open film. Each change is one undo. | Claude Code or Codex, if you want it |

The editor on its own is complete. You do not need an agent or an account to cut, grade and export
a film. A tile that needs something tells you what, and never pretends to work when it doesn't.

## VO cut and rough cut, with your agent

These two don't run inside Tokigami, your agent runs them, Claude Code or whatever you use, and I
know that sounds harder than it is. Tokigami makes the folders for the film, you point your agent
at them, and it does the job and puts the result on your timeline. When you click the vo cut or
rough cut tile, Tokigami shows you how for the film you have open, with your real folders and a
copy button on every line:

1. **The folders it made for the film:** the script, your takes, your footage, and where the
   result goes. Record already puts your takes in the right one.
2. **Once per machine:** turn on Settings › AI Integrations › Let AI agents use this window, and
   run the line the tile shows you. It tells your agent where Tokigami is. For Claude Code, after the
   install below, it's this:

   ```bash
   claude mcp add --scope user tokigami -- ~/.local/lib/tokigami/current/bin/filmcraft-cli mcp
   ```

3. **Start your agent in the film's folder**, `cd ~/films/my-film && claude`.
4. **Paste the prompts**, one at a time, and answer what it asks. The tile fills in your own
   folders; the ones below are for a film saved in `~/films/my-film`.
5. **It lands on your timeline** as a new sequence, pointing at your own takes.

Rough cut works the same way, started from the same folder. It needs Claude Code. It asks you a
few questions about the film first, then cuts chapter 1 and stops so you can look. It runs on your
Claude plan, and a whole film can cost a lot, so start with one chapter and watch what it uses.

### The prompts

**set up vocut**

```text
Set up vocut for Tokigami. Clone release v0.1.0 of https://github.com/jespermakes/tokigami-vocut into ~/.local/share/tokigami/addons/vocut/repo (git clone --depth 1 --branch v0.1.0), then check that git -C ~/.local/share/tokigami/addons/vocut/repo rev-parse HEAD prints 474d005e3fa46b6002b20521ccc81cef28a4eb99. If it prints anything else, stop and tell me, and run nothing from that folder. If it matches, run its bin/setup, as its README says. On Omarchy or Arch the packages it needs are uv and ffmpeg from pacman: ask me before anything needs sudo. Then run it once on its own example (examples/synthetic) to check it works. Keep vocut itself in that folder; its models and caches can go where its setup puts them. v0.1.0 is the release this Tokigami was checked with: take a newer one only when I name it.
```

**make a VO cut**

```text
Make a VO cut of my takes with vocut (~/.local/share/tokigami/addons/vocut/repo; if it is not set up there yet, set it up first from release v0.1.0 of https://github.com/jespermakes/tokigami-vocut, and stop if git rev-parse HEAD there does not print 474d005e3fa46b6002b20521ccc81cef28a4eb99). The script is in ~/films/my-film/script, the takes are in ~/films/my-film/2-sound/vo/raw (Tokigami's recorder puts one WAV per take there, a folder per chapter). Write the result to ~/films/my-film/vocut. Then put it on my timeline: import it from where it is into the film open in Tokigami as a new sequence, through the tokigami MCP server, and tell me the sequence's name. Never change a sequence I made. If you can't reach Tokigami, tell me the file's full path and I'll drop it on Tokigami myself.
```

**set up roughcut**

```text
Set up roughcut for Tokigami. Clone release v0.1.0 of https://github.com/jespermakes/tokigami-roughcut into ~/.local/share/tokigami/addons/roughcut/repo (git clone --depth 1 --branch v0.1.0), then check that git -C ~/.local/share/tokigami/addons/roughcut/repo rev-parse HEAD prints b0a750625faac26fa05805c29f66be28f8beead1. If it prints anything else, stop and tell me, and run nothing from that folder. If it matches, run its bin/setup, as its README says. It needs vocut: use the one in ~/.local/share/tokigami/addons/vocut/repo, and if it is not there, set vocut up there first the same way, release v0.1.0 of https://github.com/jespermakes/tokigami-vocut, commit 474d005e3fa46b6002b20521ccc81cef28a4eb99. On Omarchy or Arch ask me before anything needs sudo. Keep roughcut itself in that folder. These are the releases this Tokigami was checked with: take newer ones only when I name them.
```

**make a rough cut**

```text
Make a rough cut of my film with roughcut (~/.local/share/tokigami/addons/roughcut/repo; if it is not there, stop and tell me to run the set-up prompt first). Make its film room at ~/films/my-film/roughcut with its bin/film-room: the footage is in ~/films/my-film/footage (if that folder is empty, ask me where my footage is), the script is in ~/films/my-film/script, the takes are in ~/films/my-film/2-sound/vo/raw. Then work in the film room by its CLAUDE.md and its rough-cut skill: start the film, chapter 1 only, and ask me the brief questions first. When chapter 1 is cut, build its timeline. Then put it on my timeline: import it from where it is into the film open in Tokigami as a new sequence, through the tokigami MCP server, and tell me the sequence's name. Never change a sequence I made. If you can't reach Tokigami, tell me the file's full path and I'll drop it on Tokigami myself.
```

<!-- A video of this goes here once there is one. -->

Everything is on the keyboard, and everything you can click is also a command a script or an agent
can run.

## Install

On Omarchy (or any Arch Linux with Hyprland), on x86_64 or aarch64 (ARM, such as an Apple Silicon Mac
running Asahi Linux). Download the install script, read it, run it:

```bash
curl -fsSLO https://raw.githubusercontent.com/jespermakes/tokigami/main/packaging/tokigami/install.sh
bash install.sh
```

The two lines can be pasted together. To read the script before it runs, paste the first line on its
own, look at `install.sh` (`less install.sh`, `q` to quit), then run the second.

It installs into your own home folder and never asks for your password:

- the program in `~/.local/lib/tokigami/`
- the `tokigami` command in `~/.local/bin/`
- the launcher entry and icon in `~/.local/share/`, so it shows up in the app launcher (Super+Space,
  type `tokigami`)

It downloads the newest release from this page, checks it against the release's `SHA256SUMS` and
stops if they don't match. If a library is missing it tells you the `pacman` line to add it. It
does not run that line for you.

**Update:** run `bash install.sh` again. The version before stays on disk, so an editor you have
open keeps running. Restart it to get the new one.

**Remove:** `bash install.sh --uninstall`. Your films and settings stay in `~/.local/share/tokigami`
until you delete that folder yourself.

You can also download the `.tar.gz` from the release page by hand. Everything is inside it: unpack it
anywhere and run `bin/filmcraft`.

## The first ten minutes

1. **Open Tokigami.** You land on the Start page: a box to drop footage on, new film, open film, and
   the tiles under it.
2. **Make a new film**, save it, and drop your script on it, a plain `.txt` or `.md` file.
3. **Record**, if you want to. The script comes up in big lines. Read each one, twice if it didn't
   sit right. Or skip it and put the voice-over takes you already have in the film's takes folder.
4. **VO cut**, if you have an agent. Click the tile and do what it says. The first time takes a
   while, because your agent sets vocut up. After that a VO cut takes a minute or two.
5. **Edit.** Drop your footage on the box and start cutting. The menus show the key for everything.
6. **Export** when it's done.

Where things go: your films live wherever you save them. Tokigami keeps its own settings, autosave
and crash recovery in `~/.local/share/tokigami`, and picture caches in `~/.cache/tokigami`.

## Build it yourself

```bash
cargo build --release -p filmcraft -p filmcraft-cli
```

Rust comes from `rust-toolchain.toml` through rustup. On Arch you also need `pkgconf`, `alsa-lib`,
`libpulse`, `wayland` and `libxkbcommon`. `packaging/tokigami/build-release.sh OUT_DIR` builds the
same archive the releases carry.

Inside, the program is still called `filmcraft` and much of the code `hyprcut` (its working name).
That is on purpose: it keeps the fork close to the project it comes from.

## Where it comes from

Tokigami is a fork of [FilmCraft](https://github.com/storytold/filmcraft) by the ArtCraft team, an
open source video editor written in Rust. Almost all of the engine is theirs: decoding, the timeline,
colour, sound, export. Tokigami adds the look, the Start page, Record, the agent panel and a lot of
small things for the way I cut. If you like the engine, go give them a star.

The fork follows FilmCraft closely and merges it every week. Our own rules for people and agents are
in `AGENTS.md`. Want to help build it? `CONTRIBUTING.md` and
`DEVELOPMENT.md` show the way in.

## Licence

MIT or Apache-2.0, your choice, the same as FilmCraft (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`).
Fonts and other assets carry their own licences, listed in `ATTRIBUTION.md`.
The name Tokigami and the red seal are not part of the licence: `TRADEMARKS.md` says what you can
do with them.

## Feedback, bugs and ideas

Open an issue at [github.com/jespermakes/tokigami/issues](https://github.com/jespermakes/tokigami/issues).
Anything helps: a crash, a key that didn't do what you expected, a place where you got stuck and
didn't know what to do next. Say what you tried and what happened. If it crashed, Help › System
Info copies the version and your graphics card, paste that in too.

Cameron and I read every issue and discussion, and you should hear back within a week. Who looks
after what is in `MAINTAINERS.md`; how we treat each other is in `CODE_OF_CONDUCT.md`.

If you found a security problem, please don't open a public issue. Use GitHub's private
vulnerability report on this repo, or write to hello@jespermakes.com.

Jesper
