# Changelog

Tokigami's own version numbers. Each release names the FilmCraft version it is built on.

Every PR that changes something a user will notice adds its own line under "Unreleased", in the
same PR. The release PR gives that section its version; it opens the release's notes.

## Unreleased

- Every film gets its own folder: New Film makes it, Move and Gather fill it (#7).
- Quick import syncs a whole folder into the film (#15).
- Script panel: one script per film, Beats to Timeline, rename, export as text (#8).
- Premiere import brings titles with their words, place and size, and lists what did not come
  across (#10).
- Connect an Agent window; the agent panel works on installed copies (#11).
- Fix: when agents are let in but the connection cannot start (a taken port, an unwritable data
  folder), Connect an Agent and the agent panel say why and what to do.
- Hardware-decoded frames stay on the GPU, and the editor rests when idle (#9).
- Dialog keys work for every user, without the accessibility tree (#6).
- Fix: a film folder that cannot be read is no longer taken for an empty film folder (#12).
- Tokigami never calls FilmCraft's servers (#3).
- Credits: the start screen names no one; About says who makes Tokigami (#5).
- The public repository is now the project itself: development happens here in the open, on
  `next`, through pull requests. `DEVELOPMENT.md` explains how to take part (#1, #2).
- Maintainers, a code of conduct, a security runbook and a policy for the name and the seal
  (`MAINTAINERS.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `TRADEMARKS.md`).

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
- ~~x86_64 only on the release page. aarch64 builds from source.~~ Corrected 2026-12-21: the
  release page has had an aarch64 archive (`tokigami-0.1.0-linux-aarch64.tar.gz`, in
  `SHA256SUMS`) since the evening of the release day, 19 December.

Feedback: issues on https://github.com/jespermakes/tokigami/issues.
