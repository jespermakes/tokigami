# Feature ids (REL-n): what they were

Until 20 December 2026 some work was tracked with feature ids like `REL-22` from a roadmap that
was never published. New work uses GitHub issue numbers (`#18:`): every job gets an issue before
anyone starts it, so there is always one. RFC #14 proposes to retire `REL-` ids for good.

This table maps every `REL-` id that reached this repository to its pull request, so the history
stays readable.

| Id | Pull request | What |
|---|---|---|
| REL-22 | #2 | CI on every PR (x86_64 and aarch64) and the leak guard |
| REL-23 | #1 | Split: the public repository is the project |
| REL-24 | #4 | Install, FAQ and roadmap pages name the aarch64 build |
| REL-25 | #3 | Tokigami never calls FilmCraft's servers |
| REL-26 | (commit `86838934b`, before PRs) | Our own `AGENTS.md`: one rulebook for Tokigami |
| REL-27 | #5 | Credits: the start screen names no one, About says who makes it |
| REL-28 | #6 | Dialog keys work for every user, without the accessibility tree |
| REL-29 | #7 | Every film gets its own folder |
| REL-30 | #8 | Script panel: one script per film |
| REL-31 | #10 | Premiere import brings titles with their words, place and size |
| REL-32 | #15 | Quick import syncs a whole folder into the film |
| REL-33 | #11 | Connect an Agent window |
| REL-34 | #9 | Hardware-decoded frames stay on the GPU |
| REL-35 | #12 | A film folder that cannot be read is not taken for an empty one |

## Two commits with the wrong id

A squash merge of a PR with one commit takes that commit's subject, not the PR title. Two commits
on `next` got the wrong id that way. The PRs are right; the commits are not, and `next` is never
rewritten:

| Commit | Says | Is | Pull request |
|---|---|---|---|
| `dca81bd2b` | REL-25 | REL-27 | #5 |
| `b841cfdad` | REL-26 | REL-28 | #6 |

Since then a squash merge sets the subject to the PR title by hand (`DEVELOPMENT.md`, "How a PR is
merged").
