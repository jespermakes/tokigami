# Changelog

Tokigami's own version numbers. Tokigami began as a fork of FilmCraft and stopped following it at
FilmCraft `27a505393`, just after 0.21.1. A release that takes a fix from FilmCraft says which.

## Unreleased

- Tokigami is a hard fork: it no longer merges FilmCraft. The code it builds on is copied into
  `vendor/`, and fixes from upstream are taken one by one (`docs/tokigami/hard-fork.md`).

- The public repository is now the project itself: development happens here in the open, on
  `next`, through pull requests. `DEVELOPMENT.md` explains how to take part.

## v0.1.0 (2026-12-19)

The first public release, out to hear what trips people up. Built on FilmCraft 0.21.1.

- The Tokigami look: the granite theme, or your Omarchy theme, live, with one typeface.
- The Start page: drop footage, new film, open film, the five steps of making a film with each
  one's state, and your recent films as pictures.
- VO cut and rough cut, run by your own agent: their tiles show the folders Tokigami made for the
  film and the prompts to paste, each with a copy button. The result lands on your timeline
  through `tokigami-cli mcp`.
- Record: a teleprompter that records the voice-over line by line and keeps every take.
- The agent panel (Ctrl+J): Claude Code or Codex edits the open film through the editor's own
  commands, one undo step per change, no shell.
- Kits, sorting media into bins, music fit, the colour page and many small editing changes.
- Its own data folder (`~/.local/share/tokigami`), so it never mixes with an installed FilmCraft.

Known gaps:

- VO cut and rough cut need an agent (rough cut needs Claude Code). There is no button that
  runs them inside Tokigami yet.
- x86_64 only on the release page. aarch64 builds from source.

Feedback: issues on https://github.com/jespermakes/tokigami/issues.
