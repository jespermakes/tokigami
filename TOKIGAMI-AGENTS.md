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
replaces FilmCraft's, and FilmCraft's `ROADMAP.md` is not ours.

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
merges his own PRs when he is satisfied with how they work. Other maintainers send their PRs to his
judgment and do not merge them themselves. A maintainer may later merge into `next` only, after an
explicit yes from Jesper for that person. `main` is merged and tagged by Jesper only.

T11. A fix that lands on `main` is merged into `next` right away, with a merge commit, never a
rebase.

T12. Upstream syncs and `next` into `main` are merged with a merge commit, never squashed or
rebased. They keep the history connected.

## Agents

T13. Agents may open PRs and comment. They never approve, merge or tag, and never push to `main`
or `next`.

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

## Tokigami RFC: how a rule changes

1. **Propose.** Anyone opens a PR that changes this file. Title `RFC: <the rule in a few words>`,
   label `rfc`. The description says what changes, why, and what it costs.
2. **Agree.** Jesper and every other maintainer agree in writing in the PR: a comment that says
   "agree", or an approving review. One no, or one silence, and it does not merge.
3. **Wait.** It stays open at least two days, so nobody agrees on the run.
4. **Merge.** Jesper merges it with a merge commit. The rule binds from that commit.

A change to `DEVELOPMENT.md` that only explains a rule better is a normal PR, not an RFC.
