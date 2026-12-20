# Tokigami rules for agents and people

`AGENTS.md` is FilmCraft's file, kept word for word so upstream merges stay easy. This file holds
Tokigami's own rules. **Only a rule in this file can override `AGENTS.md`.** Where this file says
nothing, `AGENTS.md` binds as written. Where it says "FilmCraft", read "Tokigami".
`DEVELOPMENT.md` is the how-to: it explains these rules and gives the commands, but it overrides
nothing.

The key words MUST, MUST NOT, SHOULD and MAY mean what they mean in `AGENTS.md`.

## Changing these rules

T1. This file changes only through a Tokigami RFC (below). This replaces `AGENTS.md` rule 2 for
this file. `AGENTS.md` itself is never edited here except by an upstream merge, plus the one line
that points to this file.

## Overrides of AGENTS.md

T2. **Rule 2 (who changes the rules).** For Tokigami, a rule changes through a Tokigami RFC that
changes this file, not through craft-contrib.

T3. **Rule 17 (shared workflows).** Tokigami's workflows run our own steps and do not call
`storytold/craft-common-actions`. We own our checks, so a change upstream never changes what our
CI does. The other half of rule 17 holds: a CI change goes in its own PR.

T4. **Rule 37 (merging `next` into your PR).** When GitHub reports a conflict with `next`, the
author merges `next` into the PR branch and pushes. Maintainers merge their own PRs, so a conflict
is a reason on its own. Never rebase a branch someone else has reviewed or branched from.

T5. **"This repository" in `AGENTS.md`** describes FilmCraft's layout and commands. Those still
hold for the code. Our front door (`README.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`)
replaces FilmCraft's, and FilmCraft's `ROADMAP.md` is not ours. `docs/contributing.md` is a how-to
for the code only. FilmCraft's release and nightly flows (`docs/releasing.md`,
`docs/nightly-release-preparation.md`, the nightly scripts) and its packaging under
`packaging/linux`, `packaging/macos`, `packaging/windows` and `packaging/freebsd` are theirs. Ours
are `DEVELOPMENT.md` and `packaging/tokigami/`.

## Git and review

T6. `main` holds releases and urgent fixes. `next` holds the next release. Both take changes only
through a PR, for everyone.

T7. Branch from `next`. An urgent fix branches from `main`.

T8. **Commit subjects and PR titles start with an id.** `#12:` for an issue in this repository.
A feature id like `REL-18:` for a roadmap item. The two never mix: `#` is always an issue number,
letters, a dash and a number are always a feature id. Use the issue number when there is one.
Branch names are free.

T9. Every required check is green before a merge. A red check blocks it. The required checks run
on Linux x86_64 and Linux aarch64.

T10. **Who merges.** Jesper (`@jespermakes`) is the primary stakeholder and the daily user. He
merges his own PRs when he is satisfied with how they work, himself or through an agent acting on
his approval (T13). Other maintainers send their PRs to his judgment and do not merge them
themselves. A maintainer may later merge into `next` only, after an explicit yes from Jesper for
that person. A merge into `main` is Jesper's decision alone, and only Jesper tags.

T11. A fix that lands on `main` is merged into `next` right away, with a merge commit, never a
rebase.

T12. Upstream syncs and `next` into `main` are merged with a merge commit, never squashed or
rebased. They keep the history connected.

## Agents

T13. **Agents.** Agents may open PRs and comment. An agent merges a PR only with the approval of
the maintainer it works for, given for that PR or as a standing approval, and only where T10 lets
that maintainer merge. On Jesper's side, the agent session that coordinates the work merges on his
standing approval. An agent that merges says in the PR on whose behalf it merged. Agents never
approve a PR, never push to `main` or `next` directly, and never create, move or delete a tag; tags
stay with the maintainers. For merging, this replaces the "ask your operator first" in `AGENTS.md`
rule 4; the rest of rule 4 still binds.

T14. A person reads the whole diff before a PR leaves draft. The PR says that an agent wrote it,
and which one.

T15. An agent never pushes a branch without the leak guard hook installed. Nothing from the
writer's own machine goes in: no home or mount paths, no machine or drive names, no private email
addresses, no secrets, no session notes.

## Code

T16. **No GPL code.** Nothing from Kdenlive, MLT or Shotcut, and no reading their source. Their
project files are read from the format only. Whoever read GPL source for a feature does not write
its code.

T17. **Our code in our own files.** New work goes in `hyprcut*.rs` and our own modules, behind
`crate::hyprcut::enabled()`, with one-line hooks into upstream files. A change inside an upstream
file says why in the PR.

T18. **No upstream names a user meets.** FilmCraft and ArtCraft names, links and logos appear only
in the credit on the start screen and in About.

T19. **The UI thread never touches a drive.** Anything that reads or lists files runs off the UI
thread.

T20. **Tests are hidden and silent.** No window on anyone's screen, no sound.

T21. **Never lose a user's work.** Autosave, recovery, one undo step per action.

T22. **Measure speed.** A change that could slow opening, playback or scrubbing says in the PR what
it measured, before and after.

## What we keep from FilmCraft, and what we leave

We keep FilmCraft's code and the docs about its code. We do not take on storytold's process.

T23. **Storytold's process does not bind Tokigami.** Where `AGENTS.md` or FilmCraft's docs send you
to storytold's process, the rule below binds instead. Where an `AGENTS.md` rule links a
craft-contrib standard (`standards/<name>.md`), the rule's own text in `AGENTS.md` binds and the
linked standard does not, unless this file says otherwise.

- **Rules and RFCs** (rule 2, craft-contrib RFCs): a Tokigami RFC (T1, T2).
- **Issue claims** (rule 6, `standards/claims.md`): assign yourself on the issue. If you cannot,
  comment that you are on it. Say so when you stop.
- **Translations** (rule 16, craft-i18n): they go in our own catalogs,
  `crates/ui-egui/src/i18n/*.tsv`, through a normal PR. A feature PR still adds English only.
- **Fonts** (rule 25, craft-fonts): a font we add goes in this repository, with its provenance and
  licence recorded as T26 says.
- **Reusable code** (rule 9, the "Formats and codecs live in craft-libs" line): format, codec and
  widget code we write stays in our own crates. Sending it upstream is welcome, never required.
- **Shared workflows** (rule 17, craft-common-actions): T3.
- **Corpora** (`storytold/photocraft-corpus`): not ours to fetch or fill. Our test media is
  generated (`cargo xtask fixtures`) or our own, with provenance (T26).
- **Releases and nightlies**: `DEVELOPMENT.md` and `packaging/tokigami/` (T5).
- **The backlog**: our GitHub issues. `docs/gaps.md` and `docs/roadmap.md` are FilmCraft's lists,
  not ours.
- **Pull requests** (rule 34, `standards/pull-requests.md`): our PR template,
  `.github/pull_request_template.md`.

T24. **Rule 10 (git dependencies).** The pins stay: we build on craft-libs and on storytold's forks
of egui, winit and cpal. We follow the pins upstream FilmCraft sets, and a pin move is its own PR.

T25. **Clean room** (rules 23 and 24). `docs/tokigami/clean-room.md` binds in place of
`standards/clean-room.md`.

T26. **Licences** (rules 24 to 26). `docs/tokigami/licences.md` binds in place of
`standards/licences.md`. A licence that is not on our list needs a merged Tokigami RFC first, not a
craft-contrib RFC.

T27. The two files T25 and T26 name bind as if they were written in this file. They change only
through a Tokigami RFC.

## Tokigami RFC: how a rule changes

1. **Propose.** Anyone opens a PR that changes this file (or a file T27 names). Title `RFC: <the rule in a few words>`,
   label `rfc`. The description says what changes, why, and what it costs.
2. **Agree.** Jesper and every other maintainer agree in writing in the PR: a comment that says
   "agree", or an approving review. One no, or one silence, and it does not merge.
3. **Wait.** It stays open at least two days, so nobody agrees on the run.
4. **Merge.** Jesper merges it with a merge commit. The rule binds from that commit.

A change to `DEVELOPMENT.md` that only explains a rule better is a normal PR, not an RFC.
