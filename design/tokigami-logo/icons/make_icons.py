#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# SPDX-FileCopyrightText: 2026 Jesper Makes
"""Tokigami's app icon set: the frame mark. Run from anywhere: writes next to this file.

The mark is one frame of film: a red square with sprocket holes along its top and bottom edges
and its top-right corner folded down onto it, the flap lighter, the crease lit. Drawn on 21 Dec
2026 by an AI coding agent for Jesper Makes from his feedback on side-by-side options, and picked
by Jesper the same day (`docs/tokigami/look-less-japanese-2026-12-20.md`). No font, no other
source. The same geometry draws the mark in the app (`crates/ui-egui/src/hyprcut_fold_look.rs`,
`frame_mark`).

The frame is a 56 unit square (4 to 60 on a 64 grid). The holes are cut in granite, not left
transparent, so the mark reads on a light launcher as well as a dark one; the folded-away corner
is transparent.
"""
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
RED, GRANITE = "#ff5a3c", "#1d2129"
FLAP, UNDER, LIT = "#ff8b77", "#993624", "#ffcec4"  # the red toward white .30, black .40, white .70
SIZES = (16, 22, 32, 48, 64, 128, 256, 512, 1024)

S0, S1 = 4.0, 60.0  # the square
FOLD = 24.0  # how far the corner folds (0.42 of the side, as in the app at rest)
A, B, TIP = (S1 - FOLD, S0), (S1, S0 + FOLD), (S1 - FOLD, S0 + FOLD)
SHEET = [(S0, S0), A, B, (S1, S1), (S0, S1)]
SH = 2.8  # the flap's shadow offset
SHADOW = [(A[0], A[1] + SH), (B[0] - SH, B[1]), (TIP[0] - SH * 0.6, TIP[1] + SH * 0.6)]
FLAP_TRI = [A, B, TIP]
CREASE = 2.2  # the lit crease: a band along the fold, inside the flap
CREASE_BAND = [A, B, (B[0] - CREASE, B[1]), (A[0], A[1] + CREASE)]
HOLE = 4.0
HOLE_X = [11.0, 21.5, 32.0, 42.5, 53.0]  # centres
HOLES = [(x - HOLE / 2, S1 - 4.0 - HOLE, x + HOLE / 2, S1 - 4.0) for x in HOLE_X]
HOLES += [(x - HOLE / 2, S0 + 4.0, x + HOLE / 2, S0 + 4.0 + HOLE) for x in HOLE_X if x + HOLE / 2 < A[0] - HOLE / 2]


def draw(px):
    """The icon at `px` pixels: drawn 8x larger and scaled down, so the diagonals are smooth."""
    k = px * 8 / 64
    im = Image.new("RGBA", (px * 8, px * 8), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    sc = lambda pts: [(x * k, y * k) for x, y in pts]
    d.polygon(sc(SHEET), fill=RED)
    for x0, y0, x1, y1 in HOLES:
        d.rectangle((x0 * k, y0 * k, x1 * k - 1, y1 * k - 1), fill=GRANITE)
    d.polygon(sc(SHADOW), fill=UNDER)
    d.polygon(sc(FLAP_TRI), fill=FLAP)
    d.polygon(sc(CREASE_BAND), fill=LIT)
    return im.resize((px, px), Image.LANCZOS)


def pts(p):
    return " ".join(f"{x:g},{y:g}" for x, y in p)


HOLE_PATH = "".join(f"M{x0:g} {y0:g}H{x1:g}V{y1:g}H{x0:g}z" for x0, y0, x1, y1 in HOLES)
APP = f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- SPDX-License-Identifier: MIT OR Apache-2.0
     SPDX-FileCopyrightText: 2026 Jesper Makes
     Tokigami app icon: the frame mark, one frame of film with its corner folded (Jesper Makes,
     21 Dec 2026). Made by make_icons.py. -->
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 64 64">
  <polygon fill="{RED}" points="{pts(SHEET)}"/>
  <path fill="{GRANITE}" d="{HOLE_PATH}"/>
  <polygon fill="{UNDER}" points="{pts(SHADOW)}"/>
  <polygon fill="{FLAP}" points="{pts(FLAP_TRI)}"/>
  <polygon fill="{LIT}" points="{pts(CREASE_BAND)}"/>
</svg>
'''

if __name__ == "__main__":
    (HERE / "tokigami-app.svg").write_text(APP)
    out = HERE / "png"
    out.mkdir(exist_ok=True)
    for s in SIZES:
        draw(s).save(out / f"{s}-apps-tokigami.png")
