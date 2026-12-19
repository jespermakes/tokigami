---
title: Feedback
description: Where to report a problem in Tokigami and what to put in the report.
order: 70
---

# Report a problem

Tokigami is an alpha. Things will break, and we want to know about every one of them.

## Where

In the editor, **Help ▸ Report a Problem** opens this page.

Reports go to GitHub as issues: [open one here](https://github.com/jespermakes/tokigami/issues/new).
Look through the [open issues](https://github.com/jespermakes/tokigami/issues) first; if yours is
there, add what you saw to it. No GitHub account? Write to hello@jespermakes.com.

The VO cut and rough cut add-ons have their own issues:
[tokigami-vocut](https://github.com/jespermakes/tokigami-vocut/issues) and
[tokigami-roughcut](https://github.com/jespermakes/tokigami-roughcut/issues).

- **A bug or a crash:** what you did and what happened, as below.
- **An idea:** say what you were trying to do, not only what you want built. The best ideas start
  with "I was cutting and...".
- **A security problem:** never a public issue. Use GitHub's
  [private vulnerability report](https://github.com/jespermakes/tokigami/security/advisories/new),
  or write to hello@jespermakes.com.

## What to put in it

A report we can act on has five things:

1. **What you did,** step by step, from opening the film. "Opened a film, dropped a 4K clip on
   track 2, pressed Ctrl+Z" beats "undo is broken".
2. **What you expected,** and **what happened instead.**
3. **Your machine:** the output of `uname -m`, the graphics card, how much memory, and whether it is
   Omarchy or another Arch with Hyprland.
4. **The version:** what `tokigami --version` prints (`tokigami 0.1.0`, say). **Help ▸ About**
   shows it too, with the engine's version under it.
5. **What the terminal said.** Start Tokigami from a terminal with `tokigami`, make the problem
   happen, and paste what it printed.

Also useful, if you have it:

- **A screenshot,** for anything you can see.
- **The file that won't open,** or at least what camera made it and its format. Only share footage
  you are happy to share. GitHub issues are public.
- **Whether it happens every time,** or only sometimes.

Leave out anything private: your own paths and names are fine to blank out.

## If you lost work

Say so at the top of the report. Losing work is the worst bug there is, and it goes first. Before you
do anything else, look in `~/.local/share/tokigami`: autosave and crash recovery keep copies there,
and your film may still be in one of them.

## It worked

Tell us that too, now and then. "Cut a 20 minute film on a five year old laptop, no problems" tells
us more than you think.
