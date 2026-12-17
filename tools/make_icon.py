#!/usr/bin/env python3
# -*- coding: utf-8 -*-
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Silero VAD Audio-Gate contributors
"""Generates the application icon (assets/icon.png and assets/icon.ico).

Usage (requires Pillow):
    python tools/make_icon.py
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

SIZE = 1024
OUT_DIR = Path(__file__).resolve().parent.parent / "assets"

WHITE = (245, 251, 255, 255)
SLOT = (150, 196, 216, 255)
MINT = (94, 234, 212, 255)
CYAN = (103, 232, 249, 255)


def _vertical_gradient(width: int, height: int, top: tuple[int, int, int], bottom: tuple[int, int, int]) -> Image.Image:
    strip = Image.new("RGB", (1, height))
    for y in range(height):
        t = y / max(1, height - 1)
        strip.putpixel((0, y), tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)))
    return strip.resize((width, height))


def make_icon() -> Image.Image:
    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    box = (56, 56, SIZE - 56, SIZE - 56)
    radius = 220
    mask = Image.new("L", (SIZE, SIZE), 0)
    ImageDraw.Draw(mask).rounded_rectangle(box, radius=radius, fill=255)

    background = _vertical_gradient(SIZE, SIZE, (22, 54, 88), (6, 104, 110)).convert("RGBA")
    canvas.paste(background, (0, 0), mask)

    # Soft glow behind the microphone.
    glow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((230, 130, 794, 700), fill=(110, 231, 208, 95))
    glow = glow.filter(ImageFilter.GaussianBlur(120))
    glow.putalpha(ImageChops.multiply(glow.getchannel("A"), mask))
    canvas = Image.alpha_composite(canvas, glow)

    draw = ImageDraw.Draw(canvas)

    # Sound waves on the left and right.
    bars = (
        (228, 502, 622, MINT),
        (286, 430, 694, CYAN),
        (738, 430, 694, CYAN),
        (796, 502, 622, MINT),
    )
    for xc, y0, y1, color in bars:
        half = 18
        draw.rounded_rectangle((xc - half, y0, xc + half, y1), radius=half, fill=color)

    # Microphone capsule with grille.
    draw.rounded_rectangle((418, 204, 606, 554), radius=96, fill=WHITE)
    for y0 in (292, 348, 404):
        draw.rounded_rectangle((466, y0, 558, y0 + 16), radius=8, fill=SLOT)

    # Holder (U-shaped arc), stem and base.
    arc_box = (330, 318, 694, 656)
    draw.arc(arc_box, start=0, end=180, fill=WHITE, width=42)
    draw.ellipse((652, 466, 694, 508), fill=WHITE)
    draw.ellipse((330, 466, 372, 508), fill=WHITE)
    draw.rounded_rectangle((491, 650, 533, 760), radius=21, fill=WHITE)
    draw.rounded_rectangle((414, 738, 610, 780), radius=21, fill=WHITE)

    # Clip everything cleanly to the rounded area.
    canvas.putalpha(ImageChops.multiply(canvas.getchannel("A"), mask))
    return canvas


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    icon = make_icon()
    preview = icon.resize((256, 256), Image.Resampling.LANCZOS)
    preview.save(OUT_DIR / "icon.png")
    preview.save(
        OUT_DIR / "icon.ico",
        format="ICO",
        # BMP/DIB entries instead of PNG: Tk on Windows (8.6) cannot read
        # PNG-compressed ICO entries correctly and would otherwise pick the
        # first (small) image, resulting in a blurry taskbar icon.
        bitmap_format="bmp",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    print(f"written: {OUT_DIR / 'icon.png'}")
    print(f"written: {OUT_DIR / 'icon.ico'}")


if __name__ == "__main__":
    main()
