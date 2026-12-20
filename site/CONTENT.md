# tokigami.org: the content contract

The site is built from Markdown in this repo. Write a page here and the next build picks it up.
`site/` holds only the frame (layout, styles, home page, 404, build and deploy); the words live
in `docs/`.

## Where pages go

| You write | It becomes |
|---|---|
| `docs/manual/index.md` | `/manual` |
| `docs/manual/record.md` | `/manual/record` |
| `docs/manual/colour/grade.md` | `/manual/colour/grade` (a sub-folder is a sub-group in the sidebar) |
| `docs/site/vo-cut.md` | `/vo-cut` |
| `docs/manual/img/door.png` | an image, linked relatively: `![the bin](img/door.png)` |

- The manual is `docs/manual/*.md`. Its sidebar group is built from the folder.
- Project pages are `docs/site/*.md`, straight in that folder (no sub-folders). Each one is at
  the site root under its file name. `docs/site/index.md` is ignored: the home page is
  `site/src/pages/index.astro`.
- Images go in `docs/manual/img/` and are linked relatively. From a project page that is
  `../manual/img/x.png`. Both work on GitHub too.
- Lowercase file names, words joined by hyphens.

## Videos

A published video on `/videos` is one Markdown line under its `###` heading:

```markdown
[![Watch: TITLE](/videos/posters/SLUG.jpg)](https://www.youtube-nocookie.com/embed/ID?autoplay=1)
```

- The poster is ours, self-hosted in `site/public/videos/posters/SLUG.jpg` (1280x720, with a
  `.attribution` sidecar and a row in `ATTRIBUTION.md`). The build refuses a missing poster.
- Nothing loads from YouTube until a click: `site/public/video.js` turns exactly this pattern (a
  linked image whose link is a `youtube-nocookie.com/embed/` address) into the player on click.
  Without the script the link still opens the video.
- A video that is not out yet says so: "Not out yet." Never a poster for a video that does not exist.

## Frontmatter

Every page is CommonMark with YAML frontmatter:

```yaml
---
title: Record a voice-over        # required: the page heading and the tab title
description: How to record a voice-over in Tokigami.   # required: one line, for search and links
order: 5                          # optional: place in its sidebar group, low first
---
```

A page without frontmatter or without a title stops the build. Starlight's own frontmatter keys
also work if you need one (`sidebar.label`, `tableOfContents`, `pagefind`), but the three above
are the contract.

## Fixed URLs

The app links to these (`crates/engine/src/hyprcut_site.rs`), so they never move:

`/`, `/manual`, `/manual/start`, `/manual/record`, `/vo-cut`, `/rough-cut`, `/agents`, `/tips`,
`/videos`, `/people`

The navigation also promises: `/install`, `/faq`, `/about`, `/philosophy`, `/roadmap`,
`/contribute`.

Every one of these has a one-line stub in `site/stubs/` (same layout as `docs/`). A real file in
`docs/` replaces its stub. The build refuses to deploy if any of them is missing. A new page
anywhere under `docs/manual/` shows up in the manual by itself; a new project page also needs a
line in the `sidebar` of `site/astro.config.mjs`.

## What the build refuses

`site/scripts/check.mjs` runs after every build. It stops the deploy on:

- a missing page from the list above, or no search index
- an em-dash anywhere
- a private path (a drive mount under `/mnt`, a home folder under `/home`)
- FilmCraft or ArtCraft named anywhere except the footer credit, `/about` and code (a binary or
  package name in a command)
- an internal link to a page that does not exist

## How to write

Read `docs/hyprcut/philosophy-2026-12-17.md` first. Plain English, short sentences, dry rather
than cute. Flavour lines lowercase; controls, menus and keys as the app names them. Never claim
a feature, a download or a video that does not exist. Keys as `<kbd>Ctrl</kbd>+<kbd>K</kbd>`.

## Build it yourself

```bash
cd site && npm ci && npm run build      # assemble, build, check: dist/
cd site && npm run dev                  # live preview on localhost:4321
```

`site/deploy.sh` builds and puts it live on tokigami.org.

## The design

The look lives in `site/designs/tokigami/`: `design.mjs` (its CSS and Starlight component
overrides), `Home.astro` (the home page), `Hero.astro`, `Header.astro` and `theme.css`. It is the
only design; why it looks the way it does is in `docs/hyprcut/site-design-2026-12-17.md`. The
folder mechanism stays (`TG_DESIGN=<name>` picks a folder at build time, the default is in
`site/astro.config.mjs`), so a new draft can be built beside it, and `site/preview.sh <name>` puts a
draft on a Vercel preview address, never on tokigami.org. Home page words go through the voice
check (`~/brain/scripts/voicecheck.py check FILE --register article`) and stay out of block.
