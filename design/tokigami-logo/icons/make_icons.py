#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# SPDX-FileCopyrightText: 2026 Jesper Makes
"""Tokigami's app icon set: the red pixel 時 seal. Run from anywhere: writes next to this file.

Provenance (AGENTS.md rule 24): the seal is concept codex-02 (`../svg/codex-02-mark.svg`), drawn
on 16 Dec 2026 by Codex (`codex exec`) for Jesper Makes from `../brief.md`, and picked by Jesper
the same day. This script redraws it from the same rectangles; no font, no other source.

The seal is a 56 unit square (4 to 60 on the SVG's 64 grid). The icon keeps the SVG's own
transparent margin; the kanji is cut out in granite (`../editor.py`), not left transparent, so
it reads on a light launcher as well as a dark one. The same rectangles draw the seal in the
app (`crates/ui-egui/src/hyprcut_brand.rs`, `paint_mark`).
"""
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
RED, GRANITE = "#ff5a3c", "#1d2129"
SEAL = (4, 4, 60, 60)
INK = [(8, 12, 28, 52), (40, 8, 46, 30), (32, 14, 54, 20), (30, 24, 56, 30),
       (46, 32, 52, 56), (30, 36, 56, 42), (40, 50, 52, 56), (32, 44, 38, 50)]
WINDOWS = [(14, 18, 22, 29), (14, 35, 22, 46)]
SIZES = (16, 22, 32, 48, 64, 128, 256, 512, 1024)


def draw(k):
    """The icon at 64*k pixels, every edge on a whole pixel."""
    im = Image.new("RGBA", (64 * k, 64 * k), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    box = lambda r: (r[0] * k, r[1] * k, r[2] * k - 1, r[3] * k - 1)
    d.rectangle(box(SEAL), fill=RED)
    for r in INK:
        d.rectangle(box(r), fill=GRANITE)
    for r in WINDOWS:
        d.rectangle(box(r), fill=RED)
    return im


def png(size):
    if size % 64 == 0:
        return draw(size // 64)
    return draw(32).resize((size, size), Image.LANCZOS)


def path(rects):
    return "".join(f"M{x0} {y0}H{x1}V{y1}H{x0}z" for x0, y0, x1, y1 in rects)


APP = f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- SPDX-License-Identifier: MIT OR Apache-2.0
     SPDX-FileCopyrightText: 2026 Jesper Makes
     Tokigami app icon: the red pixel 時 seal (concept codex-02, by Codex for Jesper Makes,
     16 Dec 2026), kanji in granite. Made by make_icons.py. -->
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 64 64" shape-rendering="crispEdges">
  <path fill="{RED}" d="{path([SEAL])}"/>
  <path fill="{GRANITE}" d="{path(INK)}"/>
  <path fill="{RED}" d="{path(WINDOWS)}"/>
</svg>
'''

if __name__ == "__main__":
    (HERE / "tokigami-app.svg").write_text(APP)
    out = HERE / "png"
    out.mkdir(exist_ok=True)
    for s in SIZES:
        png(s).save(out / f"{s}-apps-tokigami.png")
    # preview: each size at 1:1 on granite and on a light launcher, the small ones blown up 8x
    prev = Image.new("RGBA", (1260, 1000), GRANITE)
    light = Image.new("RGBA", (1260, 280), "#e4e0d6")
    prev.paste(light, (0, 720))
    x = 20
    for s in SIZES[:-1]:
        im = png(s)
        prev.alpha_composite(im, (x, 20))
        if s <= 256:
            prev.alpha_composite(im, (x, 730))
        x += s + 20
    x = 20
    for s in (16, 22, 32):
        prev.alpha_composite(png(s).resize((s * 8, s * 8), Image.NEAREST), (x, 440))
        x += s * 8 + 40
    prev.save(HERE / "preview.png")
