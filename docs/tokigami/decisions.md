# Project decisions

Decisions about the project itself, newest first, one line each, with where it is written down.
Decisions about code live in their issue or PR. This list records; it binds nothing by itself:
the rules are in `AGENTS.md` and the policies it names.

| Date | Decision | Where |
|---|---|---|
| 2026-12-21 | Two maintainers, Jesper and Cameron, both RFC voters; `CODEOWNERS` routes review of CI, the installer, dependencies, licences and the rulebook to them. Branch rules require no approving review until the agents have a GitHub account of their own; CI plus a separate agent review stand in, and we say so. | `MAINTAINERS.md`, `.github/CODEOWNERS` |
| 2026-12-21 | A code of conduct with private reporting, a security runbook with response targets, and a policy for the name and the seal. | `CODE_OF_CONDUCT.md`, `SECURITY.md`, `TRADEMARKS.md` |
| 2026-12-21 | New work uses issue numbers; `REL-` feature ids are retired. | `docs/tokigami/feature-ids.md` |
| 2026-12-20 | Proposed, not yet agreed: Tokigami's own rulebook, rewritten for how we work. | RFC #14 |
| 2026-12-20 | Proposed, not yet agreed: stop merging FilmCraft and keep the shared crates (craft-libs) in this repository as our own code. | RFC #13 |
| 2026-12-20 | Feature PRs are squashed, with the PR title as the commit subject. Merges between `main` and `next`, upstream syncs and RFCs are merge commits. | `DEVELOPMENT.md`, "How a PR is merged" |
| 2026-12-20 | Who merges: Jesper. The agent session that coordinates his work merges into `next` on his standing approval; `main`, releases and tags only on his word. | `AGENTS.md`, rules 11 and 17; PR #1 |
| 2026-12-20 | Our own CI, with our own steps, on Linux x86_64 and aarch64. | PR #2 |
| 2026-12-20 | Contributions come in under MIT OR Apache-2.0, the project's own licences (inbound = outbound); no contributor agreement. | `CONTRIBUTING.md`, PR #1 |
| 2026-12-20 | The public repository is the project: work happens here, issue first, on `next`, through PRs; `main` holds releases. | `DEVELOPMENT.md`, PR #1 |
| 2026-12-19 | First public release, v0.1.0, for Linux x86_64 and aarch64. | `CHANGELOG.md` |
| 2026-12-16 | The editor is called Tokigami (時紙, time paper), with the red pixel 時 seal as its mark. | `TRADEMARKS.md` |
| 2026-12-12 | Tokigami is built on FilmCraft (MIT OR Apache-2.0): in a playback test on a real film it dropped no frame. | `NOTICE` |
