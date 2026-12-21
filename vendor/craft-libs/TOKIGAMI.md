# craft-libs, vendored

These crates come from [storytold/craft-libs](https://github.com/storytold/craft-libs) at commit
`a754ce614e68eaa6f767c8ede383085666f89264`, the commit FilmCraft used when Tokigami last merged
it. They are MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md` and
`licenses/` in this folder are craft-libs' own and stay with the code).

What was copied: the craft-libs crates Tokigami builds (`crates/` holds the ones we use, `vendor/`
the patched third-party crates craft-libs carries), the test-only crates their tests need
(`testkit`, `media-testkit`, `ui-test-kit` and seven crates in their dependency closure, without
those crates' own tests), plus craft-libs' workspace `Cargo.toml` and `Cargo.lock`. The rest of
craft-libs (its other crates, docs, design files, CI) was left out.

**What differs from the source, exactly:** `vendor/SOURCES.toml` lists every file left out, changed
or added, with the reason, and `scripts/vendor-verify.py` checks every file here against the source
commit byte for byte. Today: eight tone clips in `crates/audio/tests/fixtures/` are left out (our
push checks refuse media files; `scripts/vendor-fixtures.sh` makes them from that folder's README
recipe, ignored by git), and three files are changed: `Cargo.toml` (test members, and egui, winit and
craft-ai-agents pointed at `vendor/forks`), `Cargo.lock` (follows it) and `crates/print/Cargo.toml`
(winprint pointed at `vendor/forks`).

How it builds: this folder is its own Cargo workspace, excluded from ours. Our `Cargo.toml` points
at each crate by path, so `version.workspace = true` and friends resolve against this folder's
`Cargo.toml`, exactly as they did when the crates came from git. For our build, our `Cargo.lock`
counts; the `Cargo.lock` here is the lock for the tests below.

How it is tested: `scripts/vendor-test.sh` runs the tests of the crates listed as `members` in this
folder's `Cargo.toml` (the media, codec, timeline, project-format and control crates);
`scripts/vendor-test.sh --changed` runs only the ones a branch touched. Run it for every change
under `vendor/craft-libs`; a crate you change that is not a member yet gets added to `members`.

These crates are our code now. Change them here like any crate in this repository, and list the
file under `patched` in `vendor/SOURCES.toml`. To take a later fix from craft-libs, see
`scripts/upstream-watch.sh` and "Taking fixes from upstream" in `DEVELOPMENT.md`.
