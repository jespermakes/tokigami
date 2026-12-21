# Maintainers and how decisions are made

Tokigami is run by two people. This file says who they are, what each one looks after, who must
agree to a rule change, and how the review of agent-written code really works today.

## Who

| Who | GitHub | Role | Looks after |
|---|---|---|---|
| Jesper Makes | [`@jespermakes`](https://github.com/jespermakes) | owner, the daily user | what Tokigami is for, merges, releases and tags, the name and the seal, security reports, conduct reports |
| Cameron Lockey | [`@cameronlockey`](https://github.com/cameronlockey) | co-creator, developer | code review, CI and workflows, the installer and packaging, dependencies and licences, the rulebook; backup for security and conduct reports |

Both are **RFC voters**: a rule change needs a written yes from both (`AGENTS.md`, the RFC
section at the end). Nobody else's silence blocks an RFC.

`.github/CODEOWNERS` names who is asked to review which files. It routes review requests; it does
not by itself block a merge (see "Review, honestly" below).

### Joining, leaving, changing roles

A new maintainer, a maintainer stepping back, or a change to who looks after what is a PR that
changes this file, titled `RFC: maintainers: ...`, agreed by every current maintainer the same way
as a rule change. A maintainer who steps back says so in an issue, and the PR that takes them off
the table follows; their own written yes in that issue counts as their agreement.

## Who decides what

- **What goes into `next`:** Jesper, through review. His standing approval lets the agent session
  that coordinates his work merge into `next` once CI is green and the review below is done. Cameron's PRs go to Jesper's judgment. The binding text is in `AGENTS.md`: the "Who merges"
  rule and the rule on agents and merging.
- **`next` into `main`, releases and tags:** Jesper's word, every time. No standing approval
  covers them.
- **RFCs (rule changes, this file, `docs/tokigami/` policies):** both maintainers in writing, then
  Jesper merges with a merge commit. No agent merges an RFC.
- **A disagreement** on a PR is settled in that PR. If the two maintainers still disagree, the
  change waits; Jesper decides only what is his alone (above).

## Review, honestly

GitHub counts an approval only from an account other than the PR's author. Today the agents that
write most of Tokigami's code push and open PRs through Jesper's own account, so an approval from
him on their PRs is impossible, and requiring one would block every merge. That is why the branch
rules require **0 approving reviews** for now. What stands in for it:

1. CI: the required checks on Linux x86_64 and aarch64 must be green.
2. A person reads the whole diff before the PR leaves draft (`AGENTS.md`, rule 15). A second agent,
   separate from the one that wrote the change, reads it against the issue and the rules and
   reports what it found. RFC #14 proposes when that second reading may stand in for the person's;
   until it is agreed, rule 15 holds.
3. The coordinating session merges into `next` on Jesper's standing approval and says in the PR
   on whose behalf it merged.
4. Jesper uses what lands on `next` every day; anything he finds goes back as an issue.

No branch rule enforces the reading, and we say so. That changes when the agents
get a GitHub account of their own: then Jesper or Cameron can approve, the branch rules can
require one approval on `main` and a code owner's review on the paths in `CODEOWNERS`, and this
section will say so. PRs from outside contributors are read by Cameron or Jesper before they
merge.

## Answering issues and discussions

Jesper and Cameron read new issues and discussions. Expect a first answer within a week; often it
is faster, sometimes it is a "seen, not yet". Agents may help: label an issue, try to reproduce a
bug on a test machine, draft an answer. A comment an agent wrote says so in its first line, even
when it is posted from a maintainer's account. Security reports follow `SECURITY.md`, conduct
reports `CODE_OF_CONDUCT.md`.

## Where decisions are written down

Decisions about code are made in the issue or the PR. Decisions about the project itself (the
fork, licences, who merges, CI) are listed, one line each, in
[`docs/records/decisions.md`](docs/records/decisions.md), with the PR that carries them.
