#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# SPDX-FileCopyrightText: 2026 Jesper Makes
"""時を折る ("fold time") as a picture the app carries, so it never needs a Japanese font on the
machine (Jesper, 16 Dec 2026). Writes tag-jp.alpha next to this file: width and height as two
little-endian u16, then one coverage byte per pixel, row by row. The app tints it
(`crates/ui-egui/src/hyprcut_look.rs`).

Provenance (AGENTS.md rule 37): the glyphs are Noto Serif CJK JP Regular (SIL Open Font License
1.1, Google and Adobe), rasterised here; only this picture of four characters is kept, no font file.
"""
from pathlib import Path
import struct
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
FONT = "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc"
TEXT, SIZE, PAD = "時を折る", 96, 4

font = ImageFont.truetype(FONT, SIZE, index=0)  # index 0 of the collection is JP
probe = Image.new("L", (SIZE * 6, SIZE * 2))
box = ImageDraw.Draw(probe).textbbox((0, 0), TEXT, font=font)
w, h = box[2] - box[0] + 2 * PAD, box[3] - box[1] + 2 * PAD
im = Image.new("L", (w, h), 0)
ImageDraw.Draw(im).text((PAD - box[0], PAD - box[1]), TEXT, font=font, fill=255)
(HERE / "tag-jp.alpha").write_bytes(struct.pack("<HH", w, h) + im.tobytes())
im.save(HERE / "tag-jp-preview.png")
print(w, h)
