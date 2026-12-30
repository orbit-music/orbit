#!/usr/bin/env python3
"""Draws the picture behind the icons in the disk image: Orbit's dots as a comet, which flies along
the ring of a planet from the app to the Applications folder. Only needed after changing it here,
and needs macOS.

The places have to match those in assets/mac/dmg.py."""

import math
import random
import subprocess
import tempfile
from pathlib import Path

WIDTH, HEIGHT = 680, 440
APP, FOLDER, ICONS_Y = 170, 510, 232
MIDDLE = (APP + FOLDER) / 2
BACKGROUND = "#050506"
# The colors of the art on the home page in the Midnight theme, from cold to hot.
COLORS = [0x0A1F78, 0x1450D8, 0x14A4EE, 0x22D8B4, 0xA6E640, 0xFFC62E, 0xFF7A22, 0xFF3A28]
# Finder writes the names in black, so each gets something light behind it: the middle and width.
NAMES = [(APP, 54), (FOLDER, 96)]
TEXT = "Bring Orbit home to your Applications folder"

# The ring leans like the one in the app's icon, and goes through the middle of both icons.
LEAN = math.radians(14)
RING_WIDTH = 194
SIDE = (MIDDLE - APP) * math.cos(LEAN), (MIDDLE - APP) * math.sin(LEAN)
RING_HEIGHT = SIDE[1] / math.sqrt(1 - (SIDE[0] / RING_WIDTH) ** 2)
# Each ring is this much larger than the first, and fainter.
RINGS = [(1, 0.24), (1.32, 0.14), (1.68, 0.09), (2.1, 0.055)]
STARS = 90

PITCH = 6
LARGEST_DOT = 5.3
COLDEST = 0.03
# The rest of the way is behind the folder.
HOTTEST_AT = 0.86


def on_ring(angle, size=1):
    x, y = RING_WIDTH * size * math.cos(angle), RING_HEIGHT * size * math.sin(angle)
    return (
        MIDDLE + x * math.cos(LEAN) + y * math.sin(LEAN),
        ICONS_Y - x * math.sin(LEAN) + y * math.cos(LEAN),
    )


END = math.atan2(SIDE[1] / RING_HEIGHT, SIDE[0] / RING_WIDTH)
START = END - math.pi


def line(points, opacity):
    path = " L".join(f"{x:.1f} {y:.1f}" for x, y in points)
    return (
        f'<path d="M{path}" fill="none" stroke="#fff" stroke-opacity="{opacity}" '
        f'stroke-width="1.2"/>'
    )


def rings():
    for size, opacity in RINGS:
        # The comet takes the place of its half of the first ring.
        begin, turn = (END, math.pi) if size == 1 else (0, 2 * math.pi)
        yield line([on_ring(begin + turn * step / 120, size) for step in range(121)], opacity)


def stars():
    # Always the same ones.
    chance = random.Random(4)
    for _ in range(STARS):
        x, y = chance.uniform(0, WIDTH), chance.uniform(0, HEIGHT)
        radius, opacity = chance.uniform(0.4, 1.1), chance.uniform(0.08, 0.45)
        yield (
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{radius:.2f}" fill="#fff" '
            f'fill-opacity="{opacity:.2f}"/>'
        )


def color(heat):
    place = min(max(heat, 0), 1) * (len(COLORS) - 1)
    index = min(int(place), len(COLORS) - 2)
    cold, hot = (
        (rgb >> 16, rgb >> 8 & 255, rgb & 255) for rgb in (COLORS[index], COLORS[index + 1])
    )
    return tuple(round(a + (b - a) * (place - index)) for a, b in zip(cold, hot))


def comet():
    """It gets wider and hotter on its way."""
    points = []
    for step in range(201):
        t = min(step / 200 / HOTTEST_AT, 1)
        x, y = on_ring(START + (END - START) * step / 200)
        points.append((x, y, 3.6 + 9.4 * t**1.2, 0.18 + 0.82 * t))
    for x in range(0, WIDTH + 1, PITCH):
        for y in range(0, HEIGHT + 1, PITCH):
            heat = max(
                math.exp(-((x - px) ** 2 + (y - py) ** 2) / (2 * width**2)) * strength
                for px, py, width, strength in points
            )
            if heat < COLDEST:
                continue
            size = 1 + (LARGEST_DOT - 1) * heat**0.75
            red, green, blue = color(heat**0.8)
            yield (
                f'<rect x="{x - size / 2:.2f}" y="{y - size / 2:.2f}" width="{size:.2f}" '
                f'height="{size:.2f}" rx="{size * 0.26:.2f}" fill="rgb({red},{green},{blue})" '
                f'fill-opacity="{min(1, 0.25 + heat * 1.6):.2f}"/>'
            )


def names():
    for x, width in NAMES:
        yield (
            f'<rect x="{x - width / 2}" y="306" width="{width}" height="21" rx="10.5" '
            f'fill="#c6c6cf"/>'
        )


def clearing():
    """Keeps the rings out of the text."""
    stops = [(0, 0), (0.15, 1), (0.85, 1), (1, 0)]
    shades = "".join(
        f'<stop offset="{at}" stop-color="{BACKGROUND}" stop-opacity="{opacity}"/>'
        for at, opacity in stops
    )
    return (
        f'<linearGradient id="clearing">{shades}</linearGradient>'
        f'<rect x="{MIDDLE - 215}" y="361" width="430" height="25" fill="url(#clearing)"/>'
    )


DRAWING = "".join([*stars(), *rings(), clearing(), *comet(), *names()])


def picture(scale):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH * scale}" '
        f'height="{HEIGHT * scale}" viewBox="0 0 {WIDTH} {HEIGHT}">'
        f'<rect width="{WIDTH}" height="{HEIGHT}" fill="{BACKGROUND}"/>{DRAWING}'
        f'<text x="{MIDDLE}" y="378" text-anchor="middle" font-family="Helvetica Neue" '
        f'font-size="15" font-weight="500" fill="#9a9aa2">{TEXT}</text></svg>'
    )


assets = Path(__file__).parent.parent / "assets/mac"
for scale, name in [(1, "dmg.png"), (2, "dmg@2x.png")]:
    with tempfile.NamedTemporaryFile("w", suffix=".svg") as drawing:
        drawing.write(picture(scale))
        drawing.flush()
        command = ["sips", "-s", "format", "png", drawing.name, "--out", str(assets / name)]
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
