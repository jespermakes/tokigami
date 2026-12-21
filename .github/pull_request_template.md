<!-- The title starts with the issue id, then is a line in the release notes. Write it for a user:
     "#31: Quick import: sync a folder into the film", not "update import.rs".
     New work always has an issue: "#12:". Old REL- ids are listed in docs/tokigami/feature-ids.md.
     Commit subjects start with the same id. Label the PR feature, fix, docs, maintenance or
     upstream. -->

**Issue:** #<!-- number -->

## What and why

<!-- Two or three sentences. What changes for the person cutting a film? -->

## How I checked it

<!-- By opening this PR you send it under MIT OR Apache-2.0, the project's own licences
     (inbound = outbound). You keep your copyright. Only send work you have the right to give. -->

<!-- Tick what ran. Leave unticked what did not, and say why. Never tick a check that did not run. -->
- [ ] `cargo fmt --check`
- [ ] `cargo clippy -p <crate> --all-targets -- -D warnings` for: <!-- crates -->
- [ ] `cargo nextest run -p <crate> --no-fail-fast` for: <!-- crates -->, on: <!-- x86_64, aarch64, or both. CI runs both -->
- [ ] leak guard (`scripts/leak-guard.sh`)
- [ ] every commit subject starts with the id (`#12:`)
- [ ] a line under "Unreleased" in `CHANGELOG.md`, if a user will notice the change
- [ ] tried it in the app: <!-- what you did -->

## Screenshots

<!-- Required for anything a user sees. Before and after if it changed. Never real footage of
     someone who did not agree to it. Pictures for a design choice go here, not in the repo. -->

## Notes for the reviewer

<!-- Anything that touches saving, undo or recovery, anything that could slow playback (with
     `cargo xtask bench` numbers before and after), anything you are unsure of. Written by an agent?
     Say which one. -->
