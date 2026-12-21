---
title: Contribute
description: How to help with Tokigami: feedback, code, translations, testing on your machine, and manual pages.
order: 50
---

# Contribute

Tokigami is a video editor for Omarchy, made by a Danish woodworker who started filming in 2020
with no background in either and has told stories on YouTube ever since. He wanted an editor that
opens at once, plays every frame, keeps his files on his own machine and looks like it belongs on
his desktop. There wasn't one, so he built it, and on the way it made editing fun again: he wakes
up thinking about what story he can tell that day. That is the whole point. If you cut films, you
know the small things that get in the way. Here you can fix them yourself, in plain Rust, in a
project where every key does something, every action has a name, and the person you are helping is
the one at the next bench, cutting. Bring a bug you hate. Leave with it gone.

Everything happens on GitHub, at [jespermakes/tokigami](https://github.com/jespermakes/tokigami).
The add-ons have their own: [tokigami-vocut](https://github.com/jespermakes/tokigami-vocut) and
[tokigami-roughcut](https://github.com/jespermakes/tokigami-roughcut).

## Tell us what broke

The most useful thing you can do is cut a real film in Tokigami and tell us where it got in your
way. A bug report with the steps that cause it is worth more than a feature idea. How to write one:
[feedback](/feedback).

## Test it on your machine

Tokigami is made on one kind of machine: an x86_64 desktop running Omarchy. Every other
machine is news to us. If you run it on a laptop, an older machine, an ARM machine, another
Arch-with-Hyprland setup, or with an unusual camera, open an issue and tell us:

- the machine (`uname -m`, the processor, the graphics card, how much memory),
- what you did (open a film, play it, scrub, cut, export),
- what happened: did it play every frame, did anything stall, how long did the film take to open.

"It worked" is a useful report too. Say what you tried.

## Write code

Tokigami is Rust, with egui for the interface. Build it as the [install page](/install) says, then
run it from the source folder:

```bash
cargo run -p filmcraft
```

The rules that matter most:

1. **Our code in our own files.** Tokigami began as a fork of the FilmCraft engine and no longer
   merges it, but we still take fixes from it by hand. Those apply cleanly only while the engine's
   files stay close to the original, so Tokigami's own code lives in its own files (`hyprcut*.rs`,
   from its working name) behind `crate::hyprcut::enabled()`, and reaches into the engine's files
   with one-line hooks. Rewrite an engine file only when the change is worth losing upstream's
   fixes to it.
2. **No GPL code.** Nothing from Kdenlive, MLT, Shotcut or any other GPL, LGPL or AGPL project.
   Don't read their source while you work on Tokigami. Their project files may be read from the
   published file format only.
3. **Clean room.** Learn from every editor, copy none. No code, assets or wording from another
   product, and no other company's product or feature names on a feature. Describe it in your own
   words.
4. **Every action is a command.** A panel changes the film only through a registered command, so
   the keyboard, scripts and agents can do everything the mouse can.
5. **Never pretend.** Unsupported or half-done behaviour says so, in the interface and in command
   results. No "done" when part of it failed.
6. **Keyboard first.** A new control works from the keyboard, with no trap, and tells screen
   readers what it is. Colours, sizes and fonts come from the theme, so every Omarchy theme
   applies.
7. **A test that earns its place.** A bug fix comes with a test that fails without it, unless the
   fix is a few lines anyone can check by reading. Never delete or weaken a test to make a check
   pass.
8. **New dependencies** need a licence that fits MIT and Apache-2.0. Ask in an issue first if you
   are not sure.
9. **The UI thread never touches a drive.** Anything that reads footage runs on a worker. A film on
   a slow drive must never freeze the window.

`AGENTS.md` in the repository holds the full code rules, and they bind human and agent contributors
alike. Before a pull request, run the checks for the crates you changed:

```bash
cargo fmt --check
cargo clippy -p <crate> --all-targets -- -D warnings
cargo nextest run -p <crate>    # or: cargo test -p <crate>
```

and say in the pull request which ran and which did not.

For anything bigger than a small fix, open an issue first and say what you plan, so two people
don't build the same thing.

**Using a coding agent?** Fine. Point it at `AGENTS.md`. You are still the one who answers for the
change.

## Translations

Tokigami's own words are in English for now. Every piece of text goes through the translation
system, with the English as the key, so it can be translated. How translations come in is not
settled yet. If you want Tokigami in your language, open an issue and say which one.

## Write manual pages

The manual on this site is plain Markdown that lives in the same repository as the code, so a
feature and its page can change in the same commit. If a page is wrong, unclear or missing, fix it
there. The voice is plain and short: say what the thing does and which key does it. No "simply",
no "powerful", no exclamation marks.

## Security

Found a security problem? Don't open a public issue. Use GitHub's
[private vulnerability report](https://github.com/jespermakes/tokigami/security/advisories/new) on
the repository, or write to hello@jespermakes.com.

## Licence

Tokigami is MIT or Apache-2.0, and what you contribute is licensed the same way.
