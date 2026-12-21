# The hard fork: what we decided, what it costs, who keeps it up

Binding through `AGENTS.md` rules 4 and 20. Changing this file is a Tokigami RFC.

## The decision

Tokigami stops merging FilmCraft. Our last merge is FilmCraft `27a505393`. From then on:

1. **The code we took is ours.** FilmCraft's files in this repository, and the code we built on
   from other repositories, are changed here directly like any of our code.
2. **Nothing is fetched from storytold to build Tokigami.** craft-libs (commit `a754ce614e`) is
   vendored in `vendor/craft-libs`, and storytold's forks of egui, winit and cpal, plus the two
   Windows print crates craft-libs uses, in `vendor/forks`. A fresh clone builds with no repository
   of theirs online. The import is a normal PR (#13) that this rule points to; it is checked
   mechanically (below), not agreed to line by line.
3. **We take upstream fixes by hand,** on a fixed rhythm with a named owner (below).

## Why

FilmCraft moves by about a hundred commits a day, and craft-libs by more. Most of it rebuilds code
FilmCraft shares with its sister apps (documents, PDF, the suite's UI framework), which Tokigami
does not need. Every weekly merge cost a day of conflicts in files we had changed, and the merges
were the reason for our "our code in our own files" rule, which kept us from changing FilmCraft's
code where it belongs.

## What it costs, and how we pay it

- **Security and reliability fixes stop arriving on their own.** Upstream fixes parser bugs and
  hardens file handling all the time. We now have to look for them: see "Who keeps it up".
- **The repository grows.** craft-libs is 7,675 files and 2.2 million lines; the forks about 750
  files and 300,000 lines. Most of it is code we build anyway; it used to sit in Cargo's cache.
- **Upstream history is not in our tree.** The import is one commit. What we keep instead:
  - `vendor/SOURCES.toml` names the source commit of every vendored folder and every file we left
    out, changed or added, with the reason. `scripts/vendor-verify.py` checks every vendored file
    against that commit, byte for byte, and fails on any difference the manifest does not name.
    So "this is craft-libs `a754ce614e` plus these patches" is a fact a script checks, not a claim.
  - Because the files are byte for byte upstream's, an upstream commit still applies as a patch:
    `scripts/upstream-watch.sh --take SOURCE COMMIT` applies it to our copies (all or nothing),
    the same as a cherry-pick. Blame for the imported lines is upstream's, in the mirror the watch
    keeps (`git -C ~/.cache/tokigami/upstream/craft-libs.git blame a754ce614e -- PATH`).
- **Vendored tests are ours to run.** `scripts/vendor-test.sh` runs the vendored crates' own tests
  (`vendor/craft-libs/TOKIGAMI.md`); a change under `vendor/` runs it.

## The ways we weighed

| Way | Keeps history | Builds without storytold | What it costs |
|---|---|---|---|
| Keep merging FilmCraft weekly | yes | no | a day of conflicts a week; we cannot change upstream files freely |
| Fork craft-libs and the forks as `jespermakes/*` repos, pinned by commit | yes, in each fork | yes | five more public repos to keep, each with its own CI, protection and security setup; a fix is two PRs in two repos |
| `git subtree add` of craft-libs | yes, in our history | yes | our history takes craft-libs' 20,000+ commits; a squashed subtree keeps none of them, so it gains nothing over a copy |
| **Copy, with a checked manifest (chosen)** | upstream's, in the watch mirror; patches apply by `--take` | yes | one large import commit; the manifest must name every local change (the verify script enforces it) |

If the copy turns out wrong for a crate we change a lot, moving that crate to its own fork repo
later is easy: the manifest says exactly which files are still upstream's.

## Who keeps it up

- **Owner:** the maintainer on upstream duty. Today that is Jesper; he can hand it to another
  maintainer in an issue, which then names them.
- **Rhythm:** every two weeks. `scripts/upstream-watch.sh` lists what changed upstream since the
  last look, in everything we took (FilmCraft's crates and apps we still have, every folder in
  `vendor/SOURCES.toml`). `scripts/upstream-watch.sh --due` says when the next look is due and
  exits non-zero once it is late.
- **Each look ends in a PR** that moves `scripts/upstream-last-look.txt` (`--mark`; it records the
  date, who looked, and exactly the upstream heads the list showed, never newer ones). The PR
  description lists the range read, the fixes taken (each in its own commit, naming the upstream
  commit), and the ones put off with one line why. A look with nothing worth taking still lands
  its marker PR.
- **Security first.** A report that touches code we took (an upstream advisory, a CVE, an upstream
  commit that fixes a crash on hostile input) is read within two days of anyone hearing of it,
  whatever the rhythm, through the private route in `SECURITY.md`. Paths that handle control
  traffic, tokens, files or untrusted input are always in the watch list; the script refuses to
  skip them (`scripts/upstream-skip.txt` holds the few reviewed exclusions, each with its reason).

## Clones

A clone needs no `upstream` remote: the watch reads FilmCraft and the other sources from mirrors in
`~/.cache/tokigami/upstream`. An older clone that fetched FilmCraft has its version tags (v0.1.1 to
v0.21.1, and a v0.1.0 that is not ours) beside ours; `scripts/upstream-clean-clone.sh --apply`
removes the remote and every tag our GitHub repository does not have. Never `git push --tags`;
push a release tag by its name.

## Names

The rule that users meet only Tokigami's name (`AGENTS.md`, "No upstream names a user meets")
no longer has a merge to protect. What follows from it, in order:

1. Text a user reads in the app and its command-line help says Tokigami (done where we found it).
2. The binaries become `tokigami` and `tokigami-cli`, with `filmcraft` and `filmcraft-cli` kept
   as links for one release. That needs the release scripts and the installer changed in the same
   PR, so it is its own issue.
3. Crate names (`filmcraft-*`), the `FILMCRAFT_*` and `HYPRCUT_*` environment variables and the
   data folder stay as they are: users do not see them, and renaming the data folder would move
   people's settings. Revisit when there is a reason, not before.
