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

The rules live in one place, [`AGENTS.md`](https://github.com/jespermakes/tokigami/blob/next/AGENTS.md)
in the repository, and they bind people and agents alike. This page does not repeat them, so it can
never say something different. Read them before your first pull request; the ones people trip over
first are about GPL code, keeping our code in our own files, and never touching a drive from the
interface thread.

[`DEVELOPMENT.md`](https://github.com/jespermakes/tokigami/blob/next/DEVELOPMENT.md) walks you
through your first pull request, from a fork, step by step. Before a pull request, run the checks
for the crates you changed:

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
system, with the English as the key, so it can be translated. Translations are plain text files in
the repository (`crates/ui-egui/src/i18n/`) and come in through an ordinary pull request. If you
want Tokigami in your language, open an issue and say which one.

## Write manual pages

The manual on this site is plain Markdown that lives in the same repository as the code, so a
feature and its page can change in the same commit. If a page is wrong, unclear or missing, fix it
there. The voice is plain and short: say what the thing does and which key does it. No "simply",
no "powerful", no exclamation marks.

## Security

Found a security problem? Don't open a public issue. Use GitHub's
[private vulnerability report](https://github.com/jespermakes/tokigami/security/advisories/new) on
the repository, or write to hello@jespermakes.com. `SECURITY.md` says how fast we answer.

## How we treat each other

The [code of conduct](https://github.com/jespermakes/tokigami/blob/next/CODE_OF_CONDUCT.md) applies
everywhere in the project. Expect a first answer to an issue or pull request within a week.

## Licence

Tokigami is MIT or Apache-2.0, and what you contribute is licensed the same way.
