# Contributors in the About window

**About ▸ Contributors** credits everyone who contributed to FilmCraft, and **About ▸ Models** credits
the AI models named in `Co-Authored-By` trailers.

## Decision

- Two files, both **compiled into the binary** by the UI crate's `build.rs` (nothing is read from
  disk or the network at run time; the web build has them too):
  - [`contributors/contributors.json`](../contributors/contributors.json): commit stats per GitHub
    username. Never hand-edit. Release builds regenerate it for the release commit
    (`.github/workflows/release.yml`, `credits` job); the copy in the repository is not updated.
  - [`contributors/people.toml`](../contributors/people.toml): the names people chose for
    themselves. **Each contributor adds only their own entry**, in their own PR.
- Each contributor gets one line: GitHub username (always), display name (opt-in, or their synced
  GitHub profile name), real name (only if they told us), merged PRs, commits, lines added, lines
  deleted, binary assets added, binary assets removed, first and last commit date.
- The list is shown as a **grab bag** (names flowing as text) or a **table**, in the same order. It
  sorts by name, PRs, commits, lines added, lines deleted, line delta, binary assets added/removed,
  first or last commit date. The name toggle cycles **Username → Display name → Real name**; a
  missing name falls back to `@username`. Alphabetical sorting is case-insensitive and ignores the `@`.

## In FilmCraft

- The About dialog is in `crates/ui-egui/src/panels/about.rs` (Help ▸ About FilmCraft, `app.about`); it is the framework's `AboutDialog`, and its automation ids come from that dialog.

## Credit yourself

Add your entry to `contributors/people.toml` in a PR you commit yourself (every field optional):

```toml
[people.your-github-username]
real_name = "Your Name"
display_name = "Nickname"
sync_github_name = true   # use the name on your public GitHub profile as display name
```

Names show for entries committed by their own user (or by a maintainer with a `consent_source`).
Delete your entry to remove your names. Git author names and emails are never recorded.

## Tokigami's people

Tokigami names the people who started it and make it in one list: the `[tokigami.<login>]` tables
at the end of [`contributors/people.toml`](../contributors/people.toml) (`name`, `role`, `about`, `links.<kind>`,
`consent_source`, in the order shown). The FilmCraft contributor list above stays as it is.

- **App:** About (the card) lists them, one line each (`crates/ui-egui/src/hyprcut_people.rs`, the
  file compiled in). The Start page names no person: its credit ends in "tokigami.org" and a
  "people" link that opens About (`app.about`); the hero line and the key bar say "tokigami.org".
- **Site:** `/people` is `docs/site/people.md`; `site/scripts/assemble.mjs` puts the list where it
  says `<!-- people -->` (`site/scripts/people.mjs`). The footer's "these people" links to it.
- **Consent:** a person is listed only once they said yes to being credited, with the name and
  link they want, and `consent_source` records where and when. Usually Jesper asks the people who
  contribute; anyone may also add their own table in their own PR. Empty means not yet: the app and the site leave them out. To see
  them anyway, marked "waiting for consent", run the lab with `HYPRCUT_SHOW_PENDING=1` or build the
  site with `TG_SHOW_PENDING=1`; `site/scripts/check.mjs` refuses to deploy a page carrying that mark.
- **Changing it:** add or edit your own table in a PR you open yourself. A maintainer adds someone
  else only when that person said yes, and writes where in `consent_source`.
