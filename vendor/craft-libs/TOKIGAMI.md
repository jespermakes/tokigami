# craft-libs, vendored

These crates come from [storytold/craft-libs](https://github.com/storytold/craft-libs) at commit
`a754ce614e68eaa6f767c8ede383085666f89264`, the commit FilmCraft used when Tokigami last merged
it. They are MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md` and
`licenses/` in this folder are craft-libs' own and stay with the code).

What was copied: the craft-libs crates Tokigami builds (116 packages: `crates/` holds the ones we
use, `vendor/` the patched third-party crates craft-libs carries), plus its workspace `Cargo.toml`
and `Cargo.lock`. The rest of craft-libs (its other crates, docs, design files, CI) was left out.
Eight short tone clips in `crates/audio/tests/fixtures/` (`tone.aac`, `.m4a`, `.mkv`, `.mov`,
`.mp3`, `.ogg`, `.opus`, `.webm`) were left out too: our push checks refuse media files, and only
craft-libs' own audio tests read them. Every other file is byte for byte the source commit's.

How it builds: this folder is its own Cargo workspace, excluded from ours. Our `Cargo.toml` points
at each crate by path, so `version.workspace = true` and friends resolve against this folder's
`Cargo.toml`, exactly as they did when the crates came from git. Our `Cargo.lock` is the one that
counts; the `Cargo.lock` here is kept only as a record of the source commit.

These crates are our code now. Change them here like any crate in this repository. To take a later
fix from craft-libs, see `scripts/upstream-watch.sh` and "Taking fixes from upstream" in
`DEVELOPMENT.md`.

Our CI builds and lints these crates only as dependencies: their own tests do not run here. A
crate we start changing a lot is a candidate to move into the workspace proper.
