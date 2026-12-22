# Tokigami's look: fewer Japanese signs, more "fold time" (20 Dec 2026)

The name stays Tokigami. Today the app is covered in Japanese signs: the red 時 seal, 時を折る in the
top bar, on the start page, on the splash and in every empty viewer. The ask: keep the idea (the
name, the quote), turn the Japanese visuals way down, and turn up the "fold time" feel: film strips
folding together, a little sci-fi, simpler. The wallpapers that set the feel are a dark granite room
cut by one glowing vermilion crease, and a paper film strip that twists over with a red glow at the
fold.

This branch built options next to today's look, from one build, so a maintainer could pick from
pictures. Option C (Frame) was picked; see the end.

## Where a person meets Japanese signs today

| Where | What | Code |
|---|---|---|
| Top bar, start | red pixel 時 seal, TOKIGAMI, 時を折る, "fold time" | `hyprcut_look::topbar_start` |
| Top bar, Omarchy colours | the seal and "tokigami" | `hyprcut_brand::topbar_mark` |
| Start page hero | big seal, TOKIGAMI, 時を折る fold time, folded-space squares | `hyprcut_home::page` |
| Splash while a film opens | seal (moving while it loads), TOKIGAMI, 時を折る fold time | `hyprcut_fold::paint_sheet` |
| Empty source and program viewers | 時を折る and "nothing to fold yet" | `hyprcut_look::empty_viewer` |
| About card | seal, TOKIGAMI, 時を折る fold time | `hyprcut_look::about_card` |
| Key bar after a save | the seal stamped beside the page badge, hanko style | `hyprcut_look::paint_badge` |
| Busy animations | the seal's grid, some write 時 stroke by stroke | `hyprcut_busy` |
| Work card, live card, fix card, record page | the seal | `hyprcut_work`, `hyprcut_live`, `hyprcut_fix_card`, `hyprcut_record` |
| App icon and About image | the seal SVG | `design/tokigami-logo/icons/tokigami-app.svg` |

The empty bin ("This bin is empty") and the empty timeline carry no Japanese signs; the first comes
from the shared browse library. The language menu's 日本語 is a language name and stays.

## The options

Switch: `HYPRCUT_FOLD_LOOK=today|seal|crease|ribbon` (round two adds `corner|flap|frame|pleat`), read once at start, default `today` (no change).
Code: `crates/ui-egui/src/hyprcut_fold_look.rs`, with one-line hooks in our own `hyprcut_*` files.
The mark keeps the seal's red; everything else uses the palette tokens, so every Omarchy theme works.

| | Mark | Top bar | Start page and splash | Empty viewer and timeline |
|---|---|---|---|---|
| Today | red 時 seal | seal, TOKIGAMI, 時を折る fold time | folded-space squares | 時を折る |
| 1 Quiet seal | red 時 seal (the one kanji left) | seal, TOKIGAMI | folded film frames turning in toward the seal; FOLD TIME | a film strip folded down and on, creases in red |
| 2 Crease | red square, top corner folded down along a lit crease | mark, TOKIGAMI | one glowing crease across the page, the mark sitting on it like a sun on the horizon; FOLD TIME | a small crease, the upper half of the sheet lighter |
| 3 Ribbon | a film strip folded back on itself (top run, fold, bottom run) | mark, TOKIGAMI | a film strip runs behind the mark and turns over beside it, the twist glowing; FOLD TIME | the folded strip |

In every new option 時を折る is gone. About keeps the name's meaning in words ("toki, time + kami,
paper: the paper you fold time on"). In the busy state the crease mark runs a light along its
crease and the ribbon mark runs its sprocket holes along the strip; the seal keeps today's seven.

## Pictures (removed after the pick; they are in this branch's history)

Taken in a hidden X display (1920x1080, no sound, a scratch home and data folder), a test film of
generated patterns. Dark is Tokigami's own look; light is the Omarchy-colours look with a light theme.

- `look-less-japanese-2026-12-20/topbars.jpg`: the top bar, all four, dark and light
- `look-less-japanese-2026-12-20/today.jpg`: before
- `look-less-japanese-2026-12-20/seal.jpg`: option 1, Quiet seal
- `look-less-japanese-2026-12-20/crease.jpg`: option 2, Crease
- `look-less-japanese-2026-12-20/ribbon.jpg`: option 3, Ribbon

Each sheet: top bar dark and light, start page dark and light, the splash, an empty film dark and
light, and About.

## Round two (21 Dec 2026)

Feedback on round one: the red square with the folded corner (option 2) and the film strip across
the page (option 3) are liked; a folded film strip as the mark much less. Round two explores that
pair, plus one surprise. Same switch, new values: `corner`, `flap`, `frame`, `pleat`.

| | Mark | Start page and splash | Empty viewer and timeline |
|---|---|---|---|
| A Corner | the folded-corner square, clean: no line but the lit crease | the twisted strip from option 3 | a film strip whose end has its corner folded |
| B Flap | the folded-corner square; the turned-over flap shows sprocket holes, the paper's back is film | a straight strip runs in behind the mark, folds down at the mark's own 45°, shows its back, folds again and runs out | the same Z, small |
| C Frame | the folded-corner square with holes along its top and bottom edges: one frame of film | a straight strip across the page; the mark is its one red frame | three frames, the middle one with its corner folded |
| Surprise: Pleat | a red square folded into four pleats, as a paper fan | a film strip folded into pleats that shrink toward both ends, past one way, future the other; the ridges lit | the pleated strip, small |

Busy state: the corner marks breathe (the corner folds further and back); the pleat mark opens and
closes. Pictures: `round2-overview.jpg` (four start pages), `round2-topbars.jpg`, and one sheet each,
`corner.jpg`, `flap.jpg`, `frame.jpg`, `pleat.jpg`.

A lesson from the build: the pleats shrink by a fixed ratio, so their sum converges; a loop that ran
"until the page's edge" never ended on a wide window and froze the UI. Loops that walk toward an
edge in shrinking steps need a count bound.

## The pick (21 Dec 2026): C, Frame

Picked: option C, the icon and the strip. Now the look, with no switch:

- The mark everywhere (top bar, start page, splash, cards, About, busy spells, window and app
  icon): one frame of film, a red square with sprocket holes along its top and bottom edges and its
  top-right corner folded down. Busy: the corner breathes.
- Start page and splash: a film strip across the page, the mark its one red frame.
- Empty viewers and empty timeline: three frames of film in outline, the middle one folded.
- Tag line FOLD TIME; About says the name's meaning in words. No Japanese sign is left in the UI
  apart from the language menu's 日本語.
- Code: `crates/ui-egui/src/hyprcut_fold_look.rs`. The app icon: `design/tokigami-logo/icons/make_icons.py`.
- Removed: `HYPRCUT_FOLD_LOOK` and the seven other options, the 時を折る picture
  (`design/tokigami-logo/jp/`), folded space, and the trial pictures. `final.jpg` shows the result.

Also removed with the pick: the seal's drawing and grid (`hyprcut_brand`), the seal's seven busy
animations and the choice between them (`hyprcut_busy`; the busy spell stays and moves the frame
mark, and `hyprcut.busySeal`, now View ▸ Busy Mark, turns the pointer's mark on or off or plays it),
and the key bar's hanko stamp after a save. The website's logo is the frame too (`site/public/mark.svg`,
`site/src/assets/mark.svg`, the favicon), its hero runs the film strip (`site/designs/tokigami/Strip.astro`
in place of the folded squares) and its header and hero say "fold time" without 時を折る.
