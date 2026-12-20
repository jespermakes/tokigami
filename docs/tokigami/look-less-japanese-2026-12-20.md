# Tokigami's look: fewer Japanese signs, more "fold time" (20 Dec 2026)

The name stays Tokigami. Today the app is covered in Japanese signs: the red 時 seal, 時を折る in the
top bar, on the start page, on the splash and in every empty viewer. The ask: keep the idea (the
name, the quote), turn the Japanese visuals way down, and turn up the "fold time" feel: film strips
folding together, a little sci-fi, simpler. The wallpapers that set the feel are a dark granite room
cut by one glowing vermilion crease, and a paper film strip that twists over with a red glow at the
fold.

This branch builds three options next to today's look, from one build, so a maintainer can pick from
pictures. Once one is picked it becomes the look and the others and the switch go.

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

Switch: `HYPRCUT_FOLD_LOOK=today|seal|crease|ribbon`, read once at start, default `today` (no change).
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

## Pictures

Taken in a hidden X display (1920x1080, no sound, a scratch home and data folder), a test film of
generated patterns. Dark is Tokigami's own look; light is the Omarchy-colours look with a light theme.

- `look-less-japanese-2026-12-20/topbars.jpg`: the top bar, all four, dark and light
- `look-less-japanese-2026-12-20/today.jpg`: before
- `look-less-japanese-2026-12-20/seal.jpg`: option 1, Quiet seal
- `look-less-japanese-2026-12-20/crease.jpg`: option 2, Crease
- `look-less-japanese-2026-12-20/ribbon.jpg`: option 3, Ribbon

Each sheet: top bar dark and light, start page dark and light, the splash, an empty film dark and
light, and About.

## After the pick

- The picked option becomes the look; `HYPRCUT_FOLD_LOOK`, the other options and these pictures go.
- If the mark changes (Crease or Ribbon): the app icon SVG, the busy animations' grid (they still
  draw the seal's 56-cell grid and are bypassed for the new marks) and the key bar stamp follow.
- Not touched here: the start page's "washi" drop-box corner and the panel dog-ears, which are paper
  but not Japanese signs.
