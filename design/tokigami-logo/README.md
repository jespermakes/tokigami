# Tokigami's mark

Only what the build uses is here.

- `icons/`: the app icon, the red pixel 時 seal, at every launcher size (`png/`) and as SVG.
  `make_icons.py` draws them from the seal's rectangles; the app draws the same seal in
  `crates/ui-egui/src/hyprcut_brand.rs`.
- `jp/tag-jp.alpha`: 時を折る as a coverage mask the app tints (`crates/ui-egui/src/hyprcut_look.rs`),
  so no Japanese font is needed on the machine. `make_tag.py` makes it.

Provenance: the seal was drawn for Jesper Makes in December 2026 as an SVG concept by an AI
coding agent from a written brief that forbade copying any existing logo, then redrawn from
rectangles by `make_icons.py`. The 時を折る tag is a rasterised picture of four glyphs of Noto Serif
CJK JP Regular (SIL Open Font License 1.1, Google and Adobe); no font file is included.
Both: MIT OR Apache-2.0, like the rest of the code, except the glyph shapes in `tag-jp.alpha`,
which stay under the OFL.
