# Developing Tokigami

This file tells every contributor, and every contributor's agent, how we work with git and GitHub.
Read it before your first branch.

Two files:

1. `AGENTS.md`: our rules. They bind.
2. This file: the how-to. It explains the rules and gives the commands. It overrides nothing.

## What this repo is

Tokigami is a video editor for Omarchy and Linux. It is a fork of FilmCraft
(`storytold/filmcraft`, MIT OR Apache-2.0), and we merge upstream every week. That shapes most of
the rules below.

Inside, the program is still called `filmcraft` and much of our code `hyprcut` (its working name).
Leave those names alone.

## Branches

| Branch | What it is | Who writes to it |
|---|---|---|
| `main` | the last release, plus urgent fixes | PRs only: from `next`, or an urgent fix |
| `next` | what the next release will be | PRs only: features, fixes, upstream syncs |
| your branch | one piece of work | you |

- Branch from `next`. Name it for what it does: `fix/premiere-titles`, `feature/import-sync`,
  `docs/install-arm`. Branch names matter less than PR titles.
- Never push to `main` or `next` directly. The branch rules refuse it, for maintainers too.
- Outside contributors: fork, branch, PR. You need no access.

## Your first PR, step by step

New to this? Follow these steps in order. Each one is a command you can paste. Your agent can run
them for you, but read what each one does.

### Once: set up

1. **Install the tools.** `git`, the GitHub CLI `gh`, and `rustup` (the Rust version comes from
   `rust-toolchain.toml` on its own). On Arch also `pkgconf`, `alsa-lib`, `libpulse`, `wayland` and
   `libxkbcommon`. Then `cargo install cargo-nextest` for the test runner.
2. **Sign in to GitHub:** `gh auth login`.
3. **Get the code.** Pick one; the steps below show both where they differ.
   - **From a fork** (anyone, no access needed):
     ```
     gh repo fork jespermakes/tokigami --clone && cd tokigami
     git remote rename upstream tokigami
     gh repo set-default jespermakes/tokigami
     ```
     Your copy on GitHub is `origin`; ours is `tokigami`. (We rename it because in this project
     `upstream` means FilmCraft.)
   - **From a clone** (maintainers with write access):
     ```
     gh repo clone jespermakes/tokigami && cd tokigami
     ```
     Here `origin` is ours.
4. **Build it once** to see it works: `cargo build -p filmcraft` (the first build is slow).
5. **Install the leak guard hook:** `scripts/leak-guard.sh --install`. It checks every push for
   private paths and secrets before they reach GitHub.

### Every time: one piece of work

1. **Find or open an issue.** Use the template. Assign yourself (or, if you can't, comment
   "I'm on this") so nobody else starts it.
2. **Start from a fresh `next`.** Fetch ours first, every time, or you start from an old `next`:
   ```
   # from a fork
   git fetch tokigami
   git switch -c fix/short-name tokigami/next

   # from a clone
   git fetch origin
   git switch -c fix/short-name origin/next
   ```
   Pick a name that says what it does: `fix/...`, `feature/...`, `docs/...`.
3. **Make the change.** Small is good. One job per PR.
4. **Check it** for the crates you touched (the folder under `crates/` or `apps/`):
   ```
   cargo fmt
   cargo clippy -p <crate> --all-targets -- -D warnings
   cargo nextest run -p <crate> --no-fail-fast
   ```
   Fix what they report. If a check can't run on your machine, say so in the PR.
5. **Commit.** Stage the files you changed by name, never everything at once, so no stray file,
   note or secret rides along:
   ```
   git status
   git add crates/engine/src/hyprcut_import.rs docs/manual/import.md
   git diff --staged
   git commit -m "#12: Fix: what changed, in words"
   ```
   `#12` is your issue (see "Ids in commits and titles"). In the staged diff: no paths from your
   machine, no notes, no stray files.
6. **Push your branch** to your own copy, `origin` in both setups:
   `git push -u origin fix/short-name`. The hook runs here. If it refuses, fix the lines it names
   and push again.
7. **Open the PR into our `next`:**
   ```
   gh pr create --repo jespermakes/tokigami --base next --draft
   ```
   From a fork, `gh` asks which branch to use; it is `<your-username>:fix/short-name`.
   Fill in the template: the issue number, what and why, what you ran, screenshots if a user sees
   it. The title starts with the id and is a line in the release notes (below).
8. **Mark it ready** when the checks are green and you have read the whole diff yourself:
   `gh pr ready`. Watch the checks with `gh pr checks --watch`.
9. **Answer the review.** Push more commits to the same branch; the PR updates by itself. Don't
   rebase or force-push once someone has reviewed, unless they ask. If GitHub says your branch has
   a conflict with `next`: `git fetch origin && git merge origin/next`, fix the files, commit, push
   (`AGENTS.md` rule 12). From a fork, merge ours instead:
   `git fetch tokigami && git merge tokigami/next`.
10. **After the merge**, delete your branch. A feature PR is squashed (below), so Git does not see
    your branch as merged; that is why it is `-D`, not `-d`:
    `git switch --detach && git branch -D fix/short-name`. GitHub deletes the branch on its side.
    Then pick the next issue and start again at step 2.

Stuck at any step? Ask in the PR or the issue. A half-done draft PR with a question is welcome.

## The flow, in short

1. **An issue first.** Every PR points to an issue or a short feature write-up. Bugs and features
   use the templates. Small fixes can open the issue and the PR together.
2. **Say you are on it.** Assign yourself on the issue, or comment, before you write code, so two
   people do not build the same thing. Say so when you stop.
3. **Branch from `next`**, do one job. Moving code and changing what it does are separate PRs, so a
   move reads as a move.
4. **Open a PR into `next`.** The template asks for: what and why, the issue, what you ran,
   screenshots for anything a user sees. Draft until it is ready.
5. **Checks run** (below). A red check blocks the merge.
6. **Merge.** Jesper is the primary stakeholder and the one who cuts films in it every day. He
   merges his own PRs when he is satisfied with how they work (himself, or through an agent on
   his approval). Every other PR goes to his judgment: he merges it, or says what it needs. Reviews from anyone are welcome on any PR. Later a
   maintainer may merge into `next` too, once Jesper has said yes to that person. Who reviews
   what, and how agent-written PRs are checked today: `MAINTAINERS.md`.
7. **Release.** When `next` is ready, Jesper opens a PR `next` into `main`, merges it with a merge
   commit (never squash), and tags `vX.Y.Z`. Not every merge into `next` is released.

**Urgent fix:** branch from `main`, PR into `main`, tag a patch release, then merge `main` into
`next` right away (below).

## How a PR is merged

- **Feature, fix and docs PRs into `next` are squashed:** one commit per PR, so `next` reads as a
  list of changes. The commit subject is the PR title with its number:
  `gh pr merge N --squash --subject "<PR title> (#N)"`. Always pass `--subject`: for a PR with one
  commit GitHub otherwise takes that commit's subject, which has put wrong ids on `next` before
  (`docs/records/feature-ids.md`).
- **Merge commits, never squash or rebase,** for: `next` into `main`, `main` into `next`, upstream
  syncs, and RFCs. These keep history that other branches depend on.

## Ids in commits and titles

Every commit subject and every PR title starts with an id and a colon:

- `#12:` for an issue in this repository. `#` always means an issue number.
- `REL-18:` is a feature id from a roadmap that was never published. `AGENTS.md` still allows it;
  RFC #14 proposes to retire it. Open an issue and use its number, which is always possible. The
  ids so far and their PRs: [`docs/records/feature-ids.md`](docs/records/feature-ids.md).

Never write one form where the other belongs. Branch names
are free; they matter much less than PR titles.

## PR titles

GitHub lists the PR titles in the release notes, under the changelog section. After the id, write what a user would understand:

- Good: `#31: Quick import: sync a folder into the film`
- Good: `#12: Fix: Premiere titles keep their position and size`
- Bad: `claude/import-window-6e27fe`, `WIP`, `Update hyprcut_import.rs`

Label the PR `feature`, `fix`, `docs`, `maintenance` or `upstream`, so it lands in the right group
of the notes. Issues are labelled by their form: `bug`, `feature` or `maintenance`. A `bug` issue
is closed by a `fix` PR. An issue opened from the command line gets its label the same way:
`gh issue create --label bug`.

If a user will notice the change, add one line for it under "Unreleased" in `CHANGELOG.md`, in the
same PR, ending with the PR number.

## Checks on every PR

| Check | Run it yourself first |
|---|---|
| fmt | `cargo fmt --check` and `cargo xtask layers` |
| clippy | `cargo clippy -p <crate> --all-targets -- -D warnings` |
| tests | `cargo nextest run -p <crate> --no-fail-fast` (or `cargo test -p <crate>`) |
| leak guard | `scripts/leak-guard.sh` (also installs as a pre-push hook: `scripts/leak-guard.sh --install`) |
| workflows | `python3 scripts/ci_workflow_policy.py`, `shellcheck -S warning scripts/*.sh`, `actionlint` |

`scripts/ci_local.sh` runs all of them at once for your branch, the way CI does.

CI runs fmt, clippy and the tests for the crates your change reaches and what depends on them;
a push to `next` or `main` checks the whole workspace and runs the doctests. Linux aarch64 builds
on every push to `next` and `main`, on PRs into `main`, and on PRs into `next` that touch what can
differ on ARM (the toolchain, `Cargo.lock`, `crates/platform`, build scripts, CI, and any Rust file
that says `target_arch`, `target_feature`, `std::arch` or the like). On other PRs into `next` the
aarch64 jobs show as skipped, not passed; a red aarch64 run on `next` opens an issue, and nothing
else merges into `next` until a fix from a branch named `repair/...` is in.

- **A draft PR** runs the cheap checks (fmt, leak guard, workflows). Its clippy and test checks
  are red on purpose: nothing was built. Mark it ready for review and a fresh run builds.
- **A PR moved from `next` to `main`** has no result for main's two aarch64 checks, so it cannot
  merge yet: close and reopen it, or push, and a run for `main` starts. On PRs into `next` those
  two are named `clippy (aarch64, next)` and `test (aarch64, next)` for this reason.
- **The budget job** refuses to build when this repository's CI already ran a lot today (several
  runs at once, many heavy runs in the hour or the day, or many runs of any length; every re-run
  counts). The build checks then go red with "the CI budget is spent": push again later. A third
  attempt of the same run never builds. A maintainer can run the workflow by hand with
  `budget_override` and says why in the PR.
- **A newer push cancels the older run** on the same branch (`main` excepted). A push run compares
  with the last commit its branch proved, so nothing a cancelled run did not prove is skipped. A
  run you cancel by hand goes red at `fmt`: start it again.
- **assets** and **licences** run when assets or dependencies change (`cargo xtask assets`,
  `cargo deny check licenses` with `deny.toml`). They are not required yet.
- When you edit a PR's title or body, `tokigami-pr-text` scans the new text.

CI time is limited for everyone, so run the checks for your crates locally before you push, push
once with your commits batched, and keep a PR a draft until it is ready.

- Say in the PR what ran and what did not. Never report a check that did not run as passed.
- Never delete, weaken, skip or `#[ignore]` a test to make a check pass.
- Fix what a lint reports; do not silence it.
- Docs-only PRs skip the tests.

### Keeping CI within limits (both maintainers)

GitHub can switch Actions off for a whole account after a burst of runs.
The budget job is the repository's own brake for every way a run starts. On top of it:

- Merge one PR into `next`, let its run on `next` finish, then merge the next one.
- Never re-run a failed run before reading its log; at most one re-run per PR.
- Mark a PR ready only when it is done; open at most a few PRs an hour.

### When CI cannot run

If Actions is off (an account block or an outage), `next` keeps moving on local checks and `main`
waits:

- **`next`:** the repository owner takes the required checks off `next`; pull requests only, no
  force push and admins included all stay. Run `scripts/ci_local.sh` on the branch and paste its
  record into the PR, with what did not run and which architecture it covers. A PR merges on that.
- **`main`:** keeps all seven checks, so nothing is released while Actions is off.
- **When Actions is back:** the checks go back on `next` (the same seven, but the aarch64 pair
  under the names PRs into `next` report, see above), and a full run on `next` must be
  green before it goes into `main`.

## What never goes into the repo

Everything you push to GitHub is public at once, before any check runs, and it stays public even
if you delete it. So the leak guard runs before the push, not after:

- No home paths (`/home/<name>/...`, `/Users/<name>/...`), no mount paths (`/mnt/...`), no machine
  or drive names, no private email addresses. Write paths as `~/Videos/...` or `<film folder>/...`.
- No secrets, tokens or keys. No `.env` files.
- No footage, no voice recordings, no music. Test media is generated (`cargo xtask fixtures`) or
  comes from a pinned corpus.
- No notes from your own setup (agent session notes, handovers, task lists). They belong in your
  own folder, outside the repo, or in the gitignored `plan/`.

Agents write paths from their machine into notes and comments without thinking. Read the diff for
them before you push.

## Rules for the code

The rules for the code are in `AGENTS.md`, sections "Changing code", "Clean room and licences" and
"Tests", and only there, so they cannot drift apart. The ones people trip over first: no GPL code
and no reading its source, our code in our own files, no upstream names a user meets, the UI
thread never touches a drive, tests are hidden and silent, never lose a user's work, every action
is a command, and speed is measured, not felt. Read the rule itself before you rely on this list.

## Agents

Agents are welcome, under the same rules as people plus the ones in `AGENTS.md`, section "Agents"
(and rule 3 on what to ask first). How agent-written PRs are reviewed and merged today is in
`MAINTAINERS.md`, "Review, honestly". The `Co-Authored-By:` line in a commit says which agent wrote
it; About credits the models from those lines.

- Point your agent at `AGENTS.md` and this file. Most agents read `AGENTS.md` on their own;
  `CLAUDE.md` imports it for Claude Code. Keep your own setup's notes in a file outside the repo (a `CLAUDE.local.md` or a parent folder), never in a commit.

## Upstream sync

A maintainer merges `upstream/main` into `next` about once a week:

```
git fetch upstream
git switch -c upstream/sync-YYYY-MM-DD origin/next
scripts/upstream-merge.sh          # merges, resolves the known files, stops on the rest
```

Open the PR, titled `#<sync issue>: Upstream sync YYYY-MM-DD`, with the upstream commit and the
number of conflicts in the description. **Merge it
with a merge commit, never squash or rebase**: the merge commit is what keeps upstream's history
connected to ours, and every later sync depends on it.

The known files the script resolves as "keep ours": everything under `.github/` (upstream's CI,
templates and service files never come in; a file upstream adds there is removed),
`.coderabbit.yaml`, `sonar-project.properties`, `omastore.toml`, and their `README.md`,
`CONTRIBUTING.md`, `ROADMAP.md`, `SECURITY.md`, `CHANGELOG.md`, `CLAUDE.md` and `AGENTS.md`.
When upstream changed its own `AGENTS.md`, the script prints that diff: paste it in the PR, read
it, and adopt what we want through a normal PR (an RFC if it changes a rule). Nothing upstream
writes there binds us until we do. The script also stops if upstream adds an `AGENTS.md`,
`CLAUDE.md` or `GEMINI.md` below the root, since agents would load it. Any other conflict stops the script with
a list: fix those files by hand, `git add` them, and `git commit`. `scripts/upstream-merge.sh
--help` says the rest. A craft-libs pin move alone is its own PR (`AGENTS.md` rule 20).

## Merging a fix from `main` into `next`

An urgent fix lands on `main` first. Right after, someone opens a PR `main` into `next` and it is
merged with a merge commit, as soon as its checks are green.

We merge, we never rebase. Everyone's branch starts from a commit on `next`. A rebase rewrites
those commits, so every open branch would suddenly sit on history that no longer exists, and each
person would have to untangle it. A merge only adds one commit on top. Nobody's branch breaks,
and the fix shows in the history as what it is.

## Releases and versions

There is no fixed rhythm. We release when it is ready. Each release says up front what is in it
or by when it ships, and we hold to that: what is not ready moves to the next release. A verified
bugfix may ship alone as a patch.

While we are 0.x:

- **Minor** (0.3.0): new features, anything a user notices as new, any change to the film file
  format, the command ids or the automation interface.
- **Patch** (0.3.1): fixes only.
- **1.0.0** comes when the film format and the command ids are promised to stay stable.

Jesper tags `vX.Y.Z` on `main` after the release PR is merged. The release workflow builds
the Linux x86_64 and aarch64 archives and `SHA256SUMS` into a draft release; a maintainer checks it
and publishes. The release notes are the "Unreleased" section of `CHANGELOG.md`, which each PR
fills in as it lands, with GitHub's list of PR titles under it; the maintainer puts them together in
the draft. The release PR gives the section its version and date. Tags are never moved
or deleted.

## Licence

Tokigami is MIT OR Apache-2.0, your choice. **A contribution comes in under the same two licences
(inbound = outbound).** Opening a PR is the agreement: no sign-off line, no contributor agreement to
sign. Everyone keeps their own copyright. Only send work you have the right to give: your own, or
code under a licence that allows it, with its source written in the PR.

Which licences may come in, for code, dependencies, fonts and other assets:
[`docs/tokigami/licences.md`](docs/tokigami/licences.md). How we learn from other editors without
copying them: [`docs/tokigami/clean-room.md`](docs/tokigami/clean-room.md). Both bind
(`AGENTS.md` rules 33 to 35).

## What we keep from FilmCraft

FilmCraft's code and the docs about its code are ours to use and follow. Its organisation's
process is not ours: its standards, RFCs, claims, shared CI, translation and font repositories,
corpus, release and nightly flows, and its `docs/gaps.md` and `docs/roadmap.md`. `AGENTS.md` has
our rule for each (rule 4 for the docs). In short: translations go in `crates/ui-egui/src/i18n/*.tsv`, fonts and format
code stay in this repository, the backlog is our GitHub issues, releases are `packaging/tokigami/`.
We keep the craft-libs and other git pins at the commit upstream uses (`AGENTS.md` rule 20).

## Credits

About › Contributors lists everyone from the commit history by GitHub username.
`scripts/contributors.py` counts it into `contributors/contributors.json` before each release:
FilmCraft's contributors as they were, plus every commit since. A commit counts for a username when
it was made with a GitHub noreply address, or by an author name that used one elsewhere. To show
a real or display name, add your own entry to `contributors/people.toml` in a PR you commit
yourself. Each person adds only their own name.

## Security

Report vulnerabilities through GitHub's private vulnerability report on this repo, never in a public
issue. `SECURITY.md` has the response times and how maintainers fix a report in private.

## Changing the rules

A rule changes only through a Tokigami RFC: a PR that changes `AGENTS.md` or `docs/tokigami/`,
titled `RFC: ...`, that Jesper and every other maintainer agree to in writing in the PR. The
maintainers who vote are listed in `MAINTAINERS.md`. The steps are at the end of `AGENTS.md`.
Better wording here is a normal PR. `docs/records/decisions.md` lists the project's decisions so
far, one line each.

## Where we talk

Bugs, features and maintenance work in GitHub issues, ideas and bigger questions in Discussions.
Decisions about code are made in the issue or the PR, so they are written down next to the code.
Expect a first answer within a week (`MAINTAINERS.md`). `CODE_OF_CONDUCT.md` applies everywhere.
