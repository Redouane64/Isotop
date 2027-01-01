#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi
"""Makes the pictures in this folder: every texture of Last Train. Run it again after a change:

    python3 examples/last-train/textures/make.py

It gives the same files every time. It needs Pillow and numpy, and nothing else: every
picture is calculated here, from noise that repeats without a seam, and the letters of the
signs are drawn from the strokes below. Another folder can follow as an argument, to try
the pictures somewhere else first.

The materials in `../materials` say how large each picture is in the map. All of them have
about 250 pixels for a metre: those of 512 pixels cover 2 metres, those of 256 one metre.
Rain runs down, so the upper edge of a picture is up on a wall.
"""

import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

FOLDER = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent

# The few colors of the game. Everything else is gray, with little color of its own.
ORANGE = (224, 118, 24)
CREAM = (222, 214, 190)
NIGHT = (30, 44, 66)
FUSES = {"blue": (52, 110, 190), "yellow": (224, 176, 36), "red": (186, 48, 40)}


# ---------------------------------------------------------------------------------------
# Noise and other parts that every picture is built from. All of them wrap around, so
# that the right edge fits the left one, and the lower edge the upper one.


def grid(size):
    """The column and the row of every point, as two arrays."""
    width, height = size if isinstance(size, tuple) else (size, size)
    rows, columns = np.mgrid[0:height, 0:width]
    return columns.astype(np.float64), rows.astype(np.float64)


def noise(size, cells, seed):
    """Soft random values from 0 to 1. `cells` is how many lumps fit across and down."""
    width, height = size if isinstance(size, tuple) else (size, size)
    across, down = cells if isinstance(cells, tuple) else (cells, cells)
    values = np.random.default_rng(seed).random((down, across))
    x, y = grid((width, height))
    x, y = x * across / width, y * down / height
    left, top = np.floor(x).astype(int) % across, np.floor(y).astype(int) % down
    right, bottom = (left + 1) % across, (top + 1) % down
    u, v = x - np.floor(x), y - np.floor(y)
    u, v = u * u * (3 - 2 * u), v * v * (3 - 2 * v)
    upper = values[top, left] * (1 - u) + values[top, right] * u
    lower = values[bottom, left] * (1 - u) + values[bottom, right] * u
    return upper * (1 - v) + lower * v


def clouds(size, cells, seed, layers=5, rough=0.5):
    """Noise of several sizes on top of each other, around 0 and mostly from -1 to 1."""
    across, down = cells if isinstance(cells, tuple) else (cells, cells)
    total, strength = 0.0, 1.0
    for layer in range(layers):
        total = total + strength * (noise(size, (across << layer, down << layer), seed * 31 + layer) - 0.5)
        strength *= rough
    return total / total.std() / 2


def soften(values, radius):
    """Blurs, around the edges too."""
    height, width = values.shape[:2]
    fy = np.fft.fftfreq(height)[:, None]
    fx = np.fft.fftfreq(width)[None, :]
    curve = np.exp(-2 * (math.pi * radius) ** 2 * (fx * fx + fy * fy))
    if values.ndim == 3:
        return np.stack([soften(values[..., i], radius) for i in range(values.shape[2])], axis=-1)
    return np.fft.ifft2(np.fft.fft2(values) * curve).real


def step(low, high, values):
    """0 below `low`, 1 above `high`, and a soft change between them."""
    t = np.clip((values - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def around(values, period):
    """How far each value is from the nearest multiple of `period`."""
    rest = np.mod(values, period)
    return np.minimum(rest, period - rest)


def stones(size, count, seed, jitter=0.9):
    """Cells like pebbles or crystals, `count` across. For every point: how far it is
    inside its cell, counted from the border in pixels, and a random number of the cell."""
    dice = np.random.default_rng(seed)
    where = (np.stack(np.mgrid[0:count, 0:count], axis=-1) + 0.5 + jitter * (dice.random((count, count, 2)) - 0.5))
    tone = dice.random((count, count))
    x, y = grid(size)
    x, y = x * count / size, y * count / size
    column, row = np.floor(x).astype(int), np.floor(y).astype(int)
    first = np.full(x.shape, 1e9)
    second = np.full(x.shape, 1e9)
    which = np.zeros(x.shape)
    for down in (-1, 0, 1):
        for across in (-1, 0, 1):
            r, c = row + down, column + across
            point = where[r % count, c % count]
            far = np.hypot(point[..., 0] + (r - r % count) - y, point[..., 1] + (c - c % count) - x)
            closer = far < first
            second = np.where(closer, first, np.minimum(second, far))
            which = np.where(closer, tone[r % count, c % count], which)
            first = np.where(closer, far, first)
    return (second - first) * size / count / 2, which


def veins(values, width):
    """Lines of an even width where the noise `values` crosses 0: cracks, or the crests
    of small waves. From 0 to 1."""
    across = (np.roll(values, -1, axis=1) - np.roll(values, 1, axis=1)) / 2
    down = (np.roll(values, -1, axis=0) - np.roll(values, 1, axis=0)) / 2
    far = np.abs(values) / np.maximum(np.hypot(across, down), 1e-4)
    return np.exp(-((far / width) ** 2))


def relief(height, strength=1.0):
    """Light from the upper left on something with heights: a groove gets a dark line and
    a light edge. Gives a factor around 1 for the color."""
    across = np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)
    down = np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)
    return 1 - strength * (across * 0.6 + down * 0.8)


def streaks(size, seed, count, starts, length, width):
    """Marks of water that ran down: each begins at one of the rows in `starts`, is
    strongest there and fades on its way. From 0 to about 1."""
    dice = np.random.default_rng(seed)
    result = np.zeros((size, size))
    for _ in range(count):
        x = dice.random() * size
        y = dice.choice(starts) + dice.random() * 6
        long = int(dice.uniform(*length))
        wide = dice.uniform(*width)
        power = dice.uniform(0.35, 1)
        rows = (int(y) + np.arange(long)) % size
        columns = (int(x) + np.arange(-int(wide * 3), int(wide * 3) + 1)) % size
        run = np.arange(long)[:, None] / long
        drift = np.arange(-int(wide * 3), int(wide * 3) + 1)[None, :]
        # A streak gets thinner while it fades.
        shape = np.exp(-((drift / (wide * (1 - 0.6 * run))) ** 2)) * (1 - run) ** 1.3
        result[np.ix_(rows, columns)] += power * shape
    return np.clip(result, 0, 1.5)


def scratches(size, seed, count, length, angle=None, width=1):
    """Thin lines in all directions, or close to `angle` in degrees. From 0 to 1."""
    dice = np.random.default_rng(seed)
    picture = Image.new("L", (size * 2, size * 2), 0)
    draw = ImageDraw.Draw(picture)
    for _ in range(count):
        x, y = dice.random(2) * size * 2
        turn = math.radians(dice.uniform(0, 180) if angle is None else angle + dice.normal(0, 8))
        long = dice.uniform(*length) * 2
        end = (x + math.cos(turn) * long, y + math.sin(turn) * long)
        shade = int(dice.uniform(90, 255))
        for dx in (-2 * size, 0, 2 * size):
            for dy in (-2 * size, 0, 2 * size):
                draw.line((x + dx, y + dy, end[0] + dx, end[1] + dy), fill=shade, width=width * 2)
    return np.asarray(picture.resize((size, size), Image.LANCZOS)) / 255


def grain(size, seed, radius=0.6):
    """The finest detail, around 0: what keeps a surface from looking like plastic."""
    values = np.random.default_rng(seed).normal(0, 1, (size, size) if isinstance(size, int) else size[::-1])
    values = soften(values, radius)
    return values / values.std()


def mix(color, other, share):
    """`other` instead of `color`, as far as `share` says."""
    share = np.asarray(share)[..., None]
    return np.asarray(color, dtype=np.float64) * (1 - share) + np.asarray(other, dtype=np.float64) * share


def paint(color, size):
    width, height = size if isinstance(size, tuple) else (size, size)
    return np.ones((height, width, 1)) * np.asarray(color, dtype=np.float64)


def dots(size, places, radius):
    """A soft bump at each of the places, which are pairs of column and row."""
    x, y = grid(size)
    result = np.zeros((size, size))
    for column, row in places:
        far = np.hypot(around(x - column, size), around(y - row, size))
        result = np.maximum(result, np.clip(1 - (far / radius) ** 2, 0, 1))
    return result


def save(name, color, alpha=None):
    color = np.clip(np.rint(color), 0, 255).astype(np.uint8)
    if alpha is None:
        picture = Image.fromarray(color, "RGB")
    else:
        alpha = np.clip(np.rint(alpha), 0, 255).astype(np.uint8)
        picture = Image.fromarray(np.dstack([color, alpha]), "RGBA")
    picture.save(FOLDER / f"{name}.png", optimize=True)


# ---------------------------------------------------------------------------------------
# Stone


def concrete_wall():
    """Pale panels, 2 metres wide and 1 high, set like bricks. Rain left marks below
    every joint and below the holes of the formwork."""
    size = 512
    x, y = grid(size)
    upper = y < size / 2
    seam = np.where(upper, around(x, size), around(x - size / 2, size))
    joint = np.minimum(seam, around(y, size / 2))
    height = -np.exp(-((joint / 2.2) ** 2)) * 1.4
    holes = [(c + shift, r) for shift, rows in ((0, (64, 192)), (256, (320, 448))) for r in rows for c in (64, 192, 320, 448)]
    hole = dots(size, holes, 6)
    height -= hole * 1.2

    color = paint((171, 171, 166), size)
    color *= (1 + 0.05 * clouds(size, 2, 11) + 0.025 * clouds(size, 12, 12, 3))[..., None]
    # Each panel was poured on another day.
    panel = np.floor(y / 256) * 2 + np.floor(np.mod(x - np.where(upper, 0, 256), size) / size)
    color *= (1 + 0.025 * np.sin(panel * 2.4 + np.floor(y / 256)))[..., None]
    # Warmer and cooler patches.
    color += clouds(size, 3, 13)[..., None] * np.array([2.5, 0.5, -3.0])

    wet = streaks(size, 14, 70, [3, 259], (50, 230), (2, 7))
    wet += 0.8 * streaks(size, 15, 16, [70, 198, 326, 454], (40, 120), (1.5, 3))
    below = np.exp(-np.mod(y - 3, 256) / 70) * (0.5 + 0.5 * noise(size, (24, 2), 16))
    dark = np.clip(0.55 * wet + 0.35 * below, 0, 1) * (0.75 + 0.25 * noise(size, (96, 6), 17))
    color = mix(color, (96, 98, 94), 0.42 * dark)
    # Lime that the water left, in a few pale runs.
    color = mix(color, (196, 196, 190), 0.25 * streaks(size, 18, 10, [3, 259], (60, 160), (1.5, 3)))

    pores = soften((np.random.default_rng(19).random((size, size)) < 0.0012).astype(float), 0.9)
    color *= (1 - 1.5 * pores)[..., None]
    color *= (1 - 0.3 * hole)[..., None]
    color *= relief(height, 0.16)[..., None]
    color += 2.6 * grain(size, 20)[..., None]
    save("concrete-wall", color)


def concrete_floor():
    """Darker and worn smooth where people walk, with fine cracks and old stains."""
    size = 512
    color = paint((112, 112, 108), size)
    large = clouds(size, 2, 21)
    color *= (1 + 0.07 * large + 0.03 * clouds(size, 10, 22, 3))[..., None]
    # Worn places are paler and smoother.
    worn = step(0.1, 0.7, clouds(size, 3, 23, 3))
    color = mix(color, (128, 127, 121), 0.45 * worn)
    stain = step(0.3, 1.2, clouds(size, 4, 24, 4))
    color = mix(color, (84, 82, 76), 0.22 * stain)
    color += clouds(size, 3, 25)[..., None] * np.array([2.0, 0.5, -2.5])

    # Cracks follow the borders of large cells, and only some of them show.
    # Cracks wander, and only parts of them show.
    crack = veins(clouds(size, 2, 26, 2) + 0.1 * clouds(size, 24, 27, 3), 0.9) * step(-0.1, 0.5, clouds(size, 3, 28, 2))
    hair = veins(clouds(size, 5, 29, 2) + 0.12 * clouds(size, 40, 30, 2), 0.6) * step(0.3, 0.8, clouds(size, 4, 33, 2))
    crack = np.maximum(crack, 0.5 * hair)
    color *= relief(-crack, 0.1)[..., None]
    color = mix(color, (58, 57, 54), 0.7 * crack)

    pores = soften((np.random.default_rng(31).random((size, size)) < 0.002).astype(float), 0.8)
    color *= (1 - 1.4 * pores)[..., None]
    color += (3.2 * (1 - 0.6 * worn) * grain(size, 32))[..., None]
    save("concrete-floor", color)


def brick_dark():
    """Old dark red bricks, 25 centimetres long, with soot on them and in the joints."""
    size, rows, bricks = 512, 20, 8
    x, y = grid(size)
    wobble = 1.2 * clouds(size, 40, 41, 2)
    row = np.floor(y * rows / size)
    along = x * bricks / size + 0.5 * np.mod(row, 2)
    brick = np.floor(along).astype(int) % bricks
    edge = np.minimum(around(along, 1) * size / bricks, around(y * rows / size, 1) * size / rows) + wobble
    face = step(1.6, 3.6, edge)

    dice = np.random.default_rng(42)
    tone = dice.random((rows, bricks))[row.astype(int), brick]
    kind = dice.random((rows, bricks))[row.astype(int), brick]
    color = paint((78, 48, 43), size) * (0.86 + 0.24 * tone)[..., None]
    color = mix(color, (52, 43, 42), (kind < 0.16) * 0.7)            # burnt ones
    color = mix(color, (94, 66, 54), (kind > 0.88) * 0.6)            # paler ones
    color *= (1 + 0.1 * clouds(size, 48, 43, 3))[..., None]
    # Chipped corners and pits.
    pit = step(0.75, 1.1, clouds(size, 36, 44, 2))
    color = mix(color, (70, 46, 40), 0.5 * pit)

    mortar = paint((74, 71, 67), size) * (1 + 0.08 * clouds(size, 64, 45, 2))[..., None]
    color = mix(mortar, color, face)
    color *= relief(face * 1.3 - 0.3 * pit, 0.2)[..., None]

    # Soot lies in large clouds, and rain washed some of it down.
    soot = step(-0.5, 1.0, clouds(size, 2, 46, 3))
    color = mix(color, (40, 36, 36), 0.42 * soot)
    color = mix(color, (36, 33, 33), 0.22 * streaks(size, 47, 34, list(range(0, 512, 64)), (60, 200), (3, 8)))
    color += 3.0 * grain(size, 48)[..., None]
    save("brick-dark", color)


def plaster_green():
    """One wall from the floor to the ceiling, 4 metres high: oil paint in green up to
    1.1 metres, a dark line, and cream above. It only repeats sideways."""
    size = 512
    x, y = grid(size)
    line = 371                                        # 1.1 metres above the floor
    cream = paint((190, 182, 156), size)
    green = paint((78, 106, 88), size)
    cream *= (1 + 0.035 * clouds(size, 2, 51) + 0.02 * clouds(size, 9, 52, 3))[..., None]
    green *= (1 + 0.05 * clouds(size, 3, 53) + 0.02 * clouds(size, 14, 54, 3))[..., None]

    # Water came down from the ceiling, and dust settled above the line.
    wet = streaks(size, 55, 26, [0], (80, 330), (3, 9))
    damp = np.exp(-y / 60) * (0.4 + 0.6 * noise(size, (10, 1), 56))
    cream = mix(cream, (138, 128, 104), 0.38 * np.clip(wet + damp, 0, 1))
    cream = mix(cream, (150, 142, 120), 0.3 * np.exp(-np.clip(line - 6 - y, 0, None) / 10))
    # Where the paint came off, the gray plaster shows.
    bare = step(0.95, 1.1, clouds(size, 5, 57, 4) + 0.25 * clouds(size, 40, 58, 2))
    cream = mix(cream, (150, 148, 140), bare)
    cream *= relief(-bare, 0.08)[..., None]

    # Below: scuffs from shoulders and crates, and dirt close to the floor.
    scuff = soften(scratches(size, 59, 50, (10, 70), angle=0), 0.6) * step(line + 8, line + 50, y)
    green = mix(green, (118, 138, 122), 0.5 * scuff)
    chip = step(1.0, 1.15, clouds(size, 7, 60, 4) + 0.3 * clouds(size, 50, 61, 2))
    green = mix(green, (146, 144, 136), chip)
    green *= relief(-chip, 0.08)[..., None]
    green = mix(green, (52, 58, 50), 0.55 * np.exp(-(size - y) / 26) * (0.6 + 0.4 * noise(size, (14, 1), 62)))

    color = mix(cream, green, step(line - 1, line + 1, y))
    stripe = step(line - 7, line - 6, y) * (1 - step(line - 1, line, y))
    color = mix(color, (50, 62, 52), stripe)
    color *= (1 + 0.05 * (step(line - 9, line - 7, y) - step(line - 7, line - 5, y)))[..., None]
    color += 1.8 * grain(size, 63, 0.8)[..., None]
    save("plaster-green", color)


def gravel():
    """Broken stone below the track, gray with some brown."""
    size = 512
    edge, tone = stones(size, 44, 71, 1.0)
    # Smaller stones lie on top of some of the larger ones.
    upper_edge, upper_tone = stones(size, 68, 77, 1.0)
    on_top = (upper_tone > 0.45) & (upper_edge > 0.8)
    edge, tone = np.where(on_top, upper_edge, edge), np.where(on_top, (upper_tone - 0.45) / 0.55, tone)
    small, small_tone = stones(size, 96, 72)
    stone = step(0.3, 2.2, edge)
    pebble = step(0.4, 1.8, small)
    dice = clouds(size, 40, 73, 2)
    color = paint((124, 120, 113), size) * (0.76 + 0.4 * tone)[..., None]
    color = mix(color, (116, 98, 78), (tone > 0.7) * 0.6)            # brown ones
    color = mix(color, (134, 136, 138), (tone < 0.12) * 0.6)         # pale ones
    under = paint((92, 87, 80), size) * (0.75 + 0.5 * small_tone * pebble)[..., None]
    color = mix(under, color, stone)
    height = np.sqrt(np.clip(edge / 5, 0, 1)) + 0.3 * pebble * (1 - stone)
    color *= relief(height, 0.2)[..., None]
    color *= (0.9 + 0.1 * step(0.5, 4.5, edge))[..., None]
    # Dust makes the stones less different from each other.
    color = mix(color, (116, 112, 105), 0.25 + 0.2 * clouds(size, 5, 78, 3).clip(-1, 1))
    color *= (1 + 0.05 * dice + 0.06 * clouds(size, 2, 74, 3))[..., None]
    # Rust and oil from the trains.
    color = mix(color, (84, 62, 48), 0.2 * step(0.2, 1.0, clouds(size, 3, 75, 3)))
    color += 2.5 * grain(size, 76)[..., None]
    save("gravel", color)


def asphalt_wet():
    """Dark and wet. Water stands in the low places and shows the evening sky."""
    size = 512
    edge, tone = stones(size, 120, 81)
    color = paint((52, 54, 58), size) * (0.86 + 0.28 * tone)[..., None]
    color = mix(color, (92, 92, 90), (tone > 0.93) * step(0.3, 1.2, edge) * 0.5)     # pale grit
    color *= (1 + 0.06 * clouds(size, 2, 82, 3))[..., None]
    color += 2.2 * grain(size, 83)[..., None]

    crack = veins(clouds(size, 2, 84, 2) + 0.1 * clouds(size, 28, 85, 3), 0.9) * step(0.1, 0.6, clouds(size, 3, 86, 2))
    color = mix(color, (26, 27, 30), 0.7 * crack)

    low = clouds(size, 2, 87, 5, 0.6) + 0.12 * clouds(size, 24, 88, 2)
    damp = step(-0.4, 0.6, low)
    puddle = step(0.25, 1.1, low) * 0.5
    color = mix(color, (34, 36, 41), 0.65 * damp)
    sky = mix(paint((34, 46, 70), size), (52, 58, 78), step(-1, 1, clouds(size, 2, 89, 2)))
    color = mix(color, sky, puddle)
    save("asphalt-wet", color)


def planks_old():
    """Gray boards, 25 centimetres wide, lying along the picture."""
    size, boards = 512, 8
    x, y = grid(size)
    wide = size / boards
    board = np.floor(y / wide).astype(int)
    dice = np.random.default_rng(91)
    shift = dice.integers(0, size, boards)
    tone = dice.random(boards)
    end = dice.integers(0, size, boards)

    lines = clouds(size, (3, 140), 92, 3, 0.6)
    fibre = np.empty((size, size))
    for number in range(boards):
        rows = slice(int(number * wide), int((number + 1) * wide))
        fibre[rows] = np.roll(lines[rows], shift[number], axis=1)
    gap = around(y, wide)
    joint = np.abs(np.mod(x - end[board] + size / 2, size) - size / 2)
    groove = np.maximum(np.exp(-((gap / 1.6) ** 2)), np.exp(-((joint / 1.3) ** 2)))

    color = paint((122, 117, 109), size) * (0.86 + 0.24 * tone[board])[..., None]
    color *= (1 + 0.11 * fibre + 0.04 * clouds(size, (2, 24), 93, 2))[..., None]
    # Deep furrows of the grain, and the silver of wood that was long in the sun.
    furrow = step(0.7, 1.2, fibre)
    color = mix(color, (70, 66, 60), 0.55 * furrow)
    color = mix(color, (150, 148, 142), 0.3 * step(0.5, 1.1, -fibre))
    damp = step(0.2, 1.0, clouds(size, 3, 94, 3))
    color = mix(color, (84, 84, 76), 0.35 * damp)

    nails = [((end[n] + side) % size, n * wide + part * wide) for n in range(boards) for side in (-10, 10) for part in (0.25, 0.75)]
    nail = dots(size, nails, 3.2)
    color = mix(color, (88, 62, 46), 0.5 * dots(size, nails, 8))
    color = mix(color, (46, 42, 40), step(0.2, 0.7, nail))
    color *= relief(-groove * 1.2 - 0.25 * furrow, 0.2)[..., None]
    color = mix(color, (34, 32, 30), 0.8 * step(0.45, 0.9, groove))
    color += 2.5 * grain(size, 96)[..., None]
    save("planks-old", color)


# ---------------------------------------------------------------------------------------
# Metal


def rust_color(size, seed):
    """Rust is never one color: dark brown with orange where it is fresh."""
    color = mix(paint((70, 47, 38), size), (108, 68, 46), step(-0.4, 1.1, clouds(size, 14, seed, 4)))
    return color * (1 + 0.1 * grain(size, seed + 1, 1.0))[..., None]


def waves(x, period, flat):
    """The light on sheet metal that is folded into waves (`flat` 0) or into the flat
    ribs of a container (`flat` 1). The light comes from the left."""
    turn = 2 * math.pi * x / period
    if flat:
        rib = np.clip(np.cos(turn) * 2.2, -1, 1)
        slope = np.clip(-np.sin(turn) * 2.2, -1, 1) * (1 - np.abs(rib)) ** 0.5
        return 1 + 0.045 * rib - 0.17 * slope
    return 1 + 0.13 * np.cos(turn + 0.7) - 0.05 * (1 - np.cos(turn)) / 2


def metal_sheet():
    """Corrugated sheets, blue-gray, 2 metres high. Each laps over the one below, and
    rusts from its lower edge."""
    size = 512
    x, y = grid(size)
    color = paint((106, 121, 134), size)
    color *= (1 + 0.05 * clouds(size, 2, 101, 3) + 0.03 * clouds(size, (60, 3), 102, 2))[..., None]
    # Chalky paint, and dirt that the rain moved down.
    color = mix(color, (134, 144, 150), 0.3 * step(0.2, 1.0, clouds(size, 4, 103, 3)))
    color = mix(color, (70, 76, 80), 0.3 * streaks(size, 104, 40, [4], (120, 420), (3, 8)))

    screws = [(c, r) for r in (14, 270) for c in range(16, size, 64)]
    run = np.zeros((size, size))
    for column, row in screws:
        far = np.abs(np.mod(x - column + size / 2, size) - size / 2)
        below = np.mod(y - row, size)
        run += np.exp(-((far / 2.5) ** 2)) * np.exp(-below / 38) * (below < 200)
    color = mix(color, (112, 72, 48), 0.5 * np.clip(run, 0, 1))

    # Only parts of the edge rust, so that a high wall doesn't get stripes.
    up = (y - 400) / 112 + 0.3 * clouds(size, (14, 4), 106, 3) + 0.2 * clouds(size, 40, 107, 2) + 0.45 * clouds(size, (3, 1), 110, 2) - 0.2
    rusty = step(0.45, 1.0, up)
    color = mix(color, (112, 98, 88), 0.45 * step(0.0, 0.5, up) * (1 - rusty))      # stained paint above it
    color = mix(color, rust_color(size, 108), rusty)

    color *= waves(x, 32, 0)[..., None]
    lap = np.exp(-((around(y - 2, size) / 1.8) ** 2))
    color *= (1 - 0.45 * lap + 0.12 * np.exp(-((np.mod(y - 6, size)) / 2.0) ** 2))[..., None]
    side = np.exp(-((around(x - 24, size) / 1.2) ** 2))
    color *= (1 - 0.2 * side)[..., None]
    head = dots(size, screws, 4.5)
    color = mix(color, (150, 152, 150), step(0.1, 0.6, head))
    color *= relief(head, 0.25)[..., None]
    color += 2.2 * grain(size, 109)[..., None]
    save("metal-sheet", color)


def container(name, base, seed, rusty):
    """The side of a container: flat ribs, paint, and rust where it was hit."""
    size = 512
    x, y = grid(size)
    color = paint(base, size)
    color *= (1 + 0.05 * clouds(size, 2, seed, 3) + 0.035 * clouds(size, (50, 3), seed + 1, 2))[..., None]
    # Faded by the sun in patches, and streaked by rain.
    faded = step(0.1, 1.0, clouds(size, 3, seed + 2, 3))
    color = mix(color, np.asarray(base) * 0.55 + 90, 0.28 * faded)
    color = mix(color, np.asarray(base) * 0.55, 0.32 * streaks(size, seed + 3, 50, [0, 128, 256, 384], (80, 300), (2, 7)))

    edges = 0.5 + 0.5 * np.abs(np.sin(2 * math.pi * x / 64))          # ribs get hit first
    chips = clouds(size, 9, seed + 4, 5, 0.6) + 0.5 * edges + rusty
    chipped = step(1.25, 1.45, chips)
    color = mix(color, np.asarray(base) * 0.6 + (50, 28, 16), 0.5 * step(1.0, 1.3, chips) * (1 - chipped))
    color = mix(color, rust_color(size, seed + 5), chipped)
    color = mix(color, (112, 70, 46), 0.45 * streaks(size, seed + 6, 30, list(range(20, 512, 41)), (30, 140), (1.5, 4)) * (1 - chipped))

    color *= waves(x, 64, 1)[..., None]
    color *= relief(-chipped, 0.05)[..., None]
    color += 2.2 * grain(size, seed + 7)[..., None]
    save(name, color)


def metal_plate():
    """Checker plate: small raised bars that point one way and then the other."""
    size, pitch = 512, 32
    x, y = grid(size)
    height = np.zeros((size, size))
    for shift, turn in ((0, 1), (pitch / 2, -1)):
        dx = np.mod(x - shift + pitch / 2, pitch) - pitch / 2
        dy = np.mod(y - shift + pitch / 2, pitch) - pitch / 2
        along, across = (dx + turn * dy) / math.sqrt(2), (dx - turn * dy) / math.sqrt(2)
        height = np.maximum(height, np.clip(1 - (along / 10.5) ** 2 - (across / 3.4) ** 2, 0, 1) ** 0.6)
    color = paint((92, 96, 101), size)
    color *= (1 + 0.035 * clouds(size, 2, 111, 3) + 0.025 * clouds(size, 16, 112, 2))[..., None]
    worn = step(-0.4, 0.8, clouds(size, 3, 113, 3))
    # Boots polish the bars, and dirt stays between them.
    color = mix(color, (142, 146, 148), height * (0.25 + 0.4 * worn))
    color = mix(color, (66, 63, 60), 0.3 * (1 - height) * step(-0.2, 1.0, clouds(size, 6, 114, 4)))
    color = mix(color, (100, 78, 62), 0.22 * (1 - height) * step(0.5, 1.2, clouds(size, 9, 115, 4)))
    color *= relief(soften(height, 0.7), 0.3)[..., None]
    color *= (1 + 0.05 * scratches(size, 116, 120, (10, 60)))[..., None]
    color += 2.2 * grain(size, 117)[..., None]
    save("metal-plate", color)


def metal_painted():
    """Plain gray paint on steel, with scratches and a few chips. It has no joints, so
    that it fits doors, beams and frames of any size."""
    size = 512
    color = paint((116, 121, 124), size)
    color *= (1 + 0.045 * clouds(size, 2, 121, 3) + 0.02 * clouds(size, (3, 40), 122, 2))[..., None]
    color = mix(color, (92, 96, 98), 0.35 * step(0.2, 1.1, clouds(size, 3, 123, 4)))      # grime
    fine = soften(scratches(size, 124, 260, (8, 70)), 0.4)
    deep = soften(scratches(size, 125, 26, (30, 150)), 0.5)
    color = mix(color, (156, 160, 162), 0.38 * fine)
    color = mix(color, (62, 60, 60), 0.6 * deep)
    color *= relief(-deep, 0.08)[..., None]
    chips = step(1.14, 1.26, clouds(size, 22, 126, 4, 0.6))
    ring = step(1.02, 1.14, clouds(size, 22, 126, 4, 0.6)) * (1 - chips)
    color = mix(color, (136, 140, 142), 0.5 * ring)                   # the primer around a chip
    color = mix(color, rust_color(size, 127) * 0.85, chips)
    color = mix(color, (104, 76, 58), 0.3 * streaks(size, 128, 14, list(range(30, 512, 53)), (30, 110), (1.5, 3.5)) * (1 - chips))
    color *= relief(-chips, 0.06)[..., None]
    color += 2.0 * grain(size, 129)[..., None]
    save("metal-painted", color)


def duct():
    """Bare zinc-coated sheet with its crystals, folded joints every metre and rivets."""
    size = 512
    x, y = grid(size)
    edge, tone = stones(size, 26, 131)
    color = paint((150, 155, 158), size) * (0.955 + 0.09 * soften(tone, 1.0))[..., None]
    color *= (1 + 0.04 * clouds(size, 2, 132, 3) + 0.03 * clouds(size, (4, 50), 133, 2))[..., None]
    color = mix(color, (112, 114, 112), 0.3 * step(0.3, 1.1, clouds(size, 3, 134, 4)))    # dust and hand marks

    fold = np.exp(-((around(x, size / 2) / 7) ** 4))
    height = 0.9 * fold
    height -= 0.8 * np.exp(-((around(y, size / 2) / 1.6) ** 2))
    rivets = [(c, r) for c in (20, 236, 276, 492) for r in range(32, size, 64)]
    rivets += [(c, r) for r in (14, 242, 270, 498) for c in range(64, size, 64) if around(c, 256) > 40]
    rivet = dots(size, rivets, 5)
    height += rivet
    run = streaks(size, 136, 26, [18, 274], (40, 150), (2, 5))
    color = mix(color, (104, 104, 100), 0.3 * run)
    color = mix(color, (168, 172, 174), 0.5 * step(0.2, 0.8, rivet))
    color *= relief(soften(height, 0.8), 0.24)[..., None]
    color *= (1 - 0.18 * np.exp(-((around(y, size / 2) / 1.4) ** 2)))[..., None]
    color += 1.8 * grain(size, 137)[..., None]
    save("duct", color)


def stripes():
    """Orange and black, for the edges of whatever moves. Worn, but still loud."""
    size = 256
    x, y = grid(size)
    across = around(x + y + 32, 128) / math.sqrt(2)
    black = step(22.6 - 0.8, 22.6 + 0.8, across)
    orange = paint(ORANGE, size) * (1 + 0.06 * clouds(size, 3, 141, 3))[..., None]
    dark = paint((30, 30, 33), size) * (1 + 0.1 * clouds(size, 3, 142, 3))[..., None]
    color = mix(orange, dark, black)
    color = mix(color, (70, 58, 50), 0.3 * step(0.1, 1.0, clouds(size, 3, 143, 4)))       # dirt
    scratch = soften(scratches(size, 144, 70, (8, 50)), 0.4)
    color = mix(color, (120, 112, 104), 0.35 * scratch)
    chips = step(1.15, 1.3, clouds(size, 8, 145, 5, 0.6))
    color = mix(color, (76, 64, 58), chips)
    color *= relief(-chips, 0.06)[..., None]
    color += 2.0 * grain(size, 146)[..., None]
    save("stripes", color)


def fence():
    """Woven wire. Where the picture is transparent, the fence has a hole."""
    size, pitch, wire, fine = 256, 32, 1.9, 4
    x, y = grid(size * fine)
    x, y = (x + 0.5) / fine, (y + 0.5) / fine
    one = around(x + y, pitch) / math.sqrt(2)
    two = around(x - y, pitch) / math.sqrt(2)
    near = np.minimum(one, two)
    there = (near < wire).astype(float)
    # Each wire is round, and goes over and under the ones that it crosses.
    round_ = np.sqrt(np.clip(1 - (near / wire) ** 2, 0, 1))
    over = np.where(one < two, np.cos(math.pi * (x - y) / pitch), -np.cos(math.pi * (x + y) / pitch))
    light = 0.62 + 0.38 * round_ + 0.1 * over
    small = lambda values: values.reshape(size, fine, size, fine).mean(axis=(1, 3))
    alpha, light = small(there), small(light * there) / np.maximum(small(there), 1e-6)
    light = np.where(alpha > 0.02, light, 0.8)
    color = paint((150, 157, 162), size) * light[..., None]
    color = mix(color, (122, 98, 80), 0.4 * step(0.0, 1.2, clouds(size, 4, 151, 3)))      # rust
    color *= (1 + 0.05 * clouds(size, 3, 152, 2))[..., None]
    save("fence", color, 255 * np.clip(alpha * 1.25, 0, 1))


def grate():
    """Slats that lean like those of a shutter, with gaps to look through, and a bar
    every half metre."""
    size, pitch = 256, 32
    x, y = grid(size)
    part = np.mod(y, pitch)
    slat = part < 21
    bar = around(x, 128) < 7
    lean = 1.12 - 0.5 * (part / 21) ** 1.4
    lean = np.where(part < 2, 1.3, lean)
    color = paint((96, 101, 104), size) * np.where(bar, 1.0, lean)[..., None]
    bar_light = 1 + 0.12 * np.cos(np.clip(around(x, 128) / 7, 0, 1) * math.pi / 2 + 0.5) - 0.1
    color *= np.where(bar, bar_light, 1.0)[..., None]
    color *= (1 + 0.06 * clouds(size, 3, 161, 3))[..., None]
    dust = step(0.2, 1.0, clouds(size, (4, 16), 162, 3))
    color = mix(color, (124, 118, 106), 0.3 * dust * (part < 8))
    color = mix(color, (104, 74, 54), 0.35 * step(0.6, 1.2, clouds(size, 6, 163, 4)))
    color += 2.0 * grain(size, 164)[..., None]
    shadow = np.exp(-np.clip(around(x, 128) - 7, 0, None) / 3) * 0.25
    color *= np.where(bar, 1.0, 1 - shadow)[..., None]
    save("grate", color, np.where(slat | bar, 255, 0))


def glass_dirty():
    """A pane that nobody has cleaned for years. The alpha is how much of it hides what
    is behind: little in the clean places, more where dust and runs of rain are."""
    size = 256
    dirt = step(-0.3, 1.3, clouds(size, 2, 171, 4))
    run = streaks(size, 172, 44, list(range(0, 256, 16)), (40, 160), (1.5, 5)) * 0.7
    specks = soften((np.random.default_rng(173).random((size, size)) < 0.003).astype(float), 1.0) * 6
    dirty = np.clip(0.75 * dirt + 0.4 * run + specks, 0, 1)
    color = mix(paint((150, 164, 166), size), (126, 120, 104), dirty)
    color *= (1 + 0.04 * clouds(size, 5, 174, 2))[..., None]
    color += 1.5 * grain(size, 175)[..., None]
    save("glass-dirty", color, 44 + 120 * dirty)


def water():
    """Dark green-blue water with the soft lines of small waves. Players see through it."""
    size = 256
    large, _ = stones(size, 5, 181, 1.0)
    fine, _ = stones(size, 9, 182, 1.0)
    # The crests are thin and soft: strong ones would look like a pattern from above.
    crest = soften(np.exp(-((large / 2.2) ** 2)) + 0.5 * np.exp(-((fine / 1.6) ** 2)), 2.4)
    crest = np.clip(crest / crest.max(), 0, 1)
    other = step(-1, 1, clouds(size, 6, 183, 3))
    glint = step(0.75, 1.0, crest)
    color = mix(paint((20, 56, 64), size), (12, 38, 50), step(-0.8, 0.8, clouds(size, 2, 184, 2)))
    color = mix(color, (44, 92, 98), 0.45 * crest + 0.12 * other)
    color = mix(color, (110, 150, 150), 0.25 * glint)
    save("water", color, 176 + 36 * crest)


# ---------------------------------------------------------------------------------------
# Lamps


def lamp(name, color):
    """The cover of a lamp: milky glass pressed into small prisms. It repeats, so a lamp
    can have any size."""
    size, cell = 64, 8
    x, y = grid(size)
    u, v = np.mod(x, cell) / cell - 0.5, np.mod(y, cell) / cell - 0.5
    prism = 1 - 2 * np.maximum(np.abs(u), np.abs(v))
    light = 0.84 + 0.16 * step(0.0, 0.9, prism)
    light += 0.03 * (u + v) * (prism < 0.5)
    result = mix(paint(color, size) * light[..., None], (255, 255, 255), 0.35 * step(0.3, 1.0, prism))
    save(name, result)


# ---------------------------------------------------------------------------------------
# Signs. The letters are made of straight strokes on a grid 4 wide and 6 high, which
# looks like the stencils of a rail yard.

ROUND = [(1, 0), (3, 0), (4, 1), (4, 5), (3, 6), (1, 6), (0, 5), (0, 1), (1, 0)]
BOWL = [(0, 6), (0, 0), (3, 0), (4, 1), (4, 2.5), (3, 3.5), (0, 3.5)]
LETTERS = {
    "A": (4, [[(0, 6), (0, 2), (1.3, 0), (2.7, 0), (4, 2), (4, 6)], [(0, 4), (4, 4)]]),
    "B": (4, [[(0, 3), (3, 3), (4, 2), (4, 1), (3, 0), (0, 0), (0, 6), (3, 6), (4, 5), (4, 4), (3, 3)]]),
    "C": (4, [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5)]]),
    "D": (4, [[(0, 0), (3, 0), (4, 1), (4, 5), (3, 6), (0, 6), (0, 0)]]),
    "E": (3.6, [[(3.6, 0), (0, 0), (0, 6), (3.6, 6)], [(0, 3), (2.8, 3)]]),
    "F": (3.6, [[(3.6, 0), (0, 0), (0, 6)], [(0, 3), (2.8, 3)]]),
    "G": (4, [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3.2), (2.3, 3.2)]]),
    "H": (4, [[(0, 0), (0, 6)], [(4, 0), (4, 6)], [(0, 3), (4, 3)]]),
    "I": (0, [[(0, 0), (0, 6)]]),
    "J": (3.6, [[(3.6, 0), (3.6, 5), (2.6, 6), (1, 6), (0, 5)]]),
    "K": (4, [[(0, 0), (0, 6)], [(4, 0), (0, 3.6)], [(1.5, 2.5), (4, 6)]]),
    "L": (3.4, [[(0, 0), (0, 6), (3.4, 6)]]),
    "M": (5, [[(0, 6), (0, 0), (2.5, 3.6), (5, 0), (5, 6)]]),
    "N": (4, [[(0, 6), (0, 0), (4, 6), (4, 0)]]),
    "O": (4, [ROUND]),
    "P": (4, [BOWL]),
    "Q": (4, [ROUND, [(2.5, 4.5), (4.2, 6.3)]]),
    "R": (4, [BOWL, [(2, 3.5), (4, 6)]]),
    "S": (4, [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 2), (1, 3), (3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)]]),
    "T": (4, [[(0, 0), (4, 0)], [(2, 0), (2, 6)]]),
    "U": (4, [[(0, 0), (0, 5), (1, 6), (3, 6), (4, 5), (4, 0)]]),
    "V": (4, [[(0, 0), (2, 6), (4, 0)]]),
    "W": (5.4, [[(0, 0), (1.3, 6), (2.7, 2), (4.1, 6), (5.4, 0)]]),
    "X": (4, [[(0, 0), (4, 6)], [(4, 0), (0, 6)]]),
    "Y": (4, [[(0, 0), (2, 3), (4, 0)], [(2, 3), (2, 6)]]),
    "Z": (4, [[(0, 0), (4, 0), (0, 6), (4, 6)]]),
    "0": (4, [ROUND]),
    "1": (1.6, [[(0, 1.4), (1.6, 0), (1.6, 6)]]),
    "2": (4, [[(0, 1), (1, 0), (3, 0), (4, 1), (4, 2.2), (0, 6), (4, 6)]]),
    "3": (4, [[(0, 1), (1, 0), (3, 0), (4, 1), (4, 2), (3, 3), (1.6, 3)], [(3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)]]),
    "4": (4, [[(3, 6), (3, 0), (0, 4.2), (4, 4.2)]]),
    "5": (4, [[(4, 0), (0, 0), (0, 2.6), (3, 2.6), (4, 3.6), (4, 5), (3, 6), (1, 6), (0, 5)]]),
    "6": (4, [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3.8), (3, 2.8), (0, 2.8)]]),
    "7": (4, [[(0, 0), (4, 0), (1.6, 6)]]),
    "8": (4, [[(1, 3), (0, 2), (0, 1), (1, 0), (3, 0), (4, 1), (4, 2), (3, 3), (1, 3), (0, 4), (0, 5), (1, 6), (3, 6), (4, 5), (4, 4), (3, 3)]]),
    "9": (4, [[(0, 5), (1, 6), (3, 6), (4, 5), (4, 1), (3, 0), (1, 0), (0, 1), (0, 2.2), (1, 3.2), (4, 3.2)]]),
    " ": (2, []),
}
FINE = 4      # Signs are drawn four times as large and made smaller, for smooth edges.


def stroke(draw, points, thick, fill):
    draw.line(points, fill=fill, width=int(thick), joint="curve")
    for x, y in (points[0], points[-1]):
        draw.ellipse((x - thick / 2, y - thick / 2, x + thick / 2, y + thick / 2), fill=fill)


def text_width(text, unit, space):
    return sum(LETTERS[letter][0] * unit + space for letter in text) - space


def write(draw, text, middle, height, fill, weight=0.17, room=None):
    """Writes `text` with its middle at `middle`. `height` is that of the letters, or
    less if the text would be wider than `room`."""
    if room:
        height = min(height, height * room / text_width(text, height / 6, height * weight * 2.1))
    unit = height / 6
    thick = height * weight
    space = thick * 2.1
    x = middle[0] - text_width(text, unit, space) / 2
    top = middle[1] - height / 2
    for letter in text:
        wide, lines = LETTERS[letter]
        for line in lines:
            stroke(draw, [(x + px * unit, top + py * unit) for px, py in line], thick, fill)
        x += wide * unit + space


def board(size, ground, edge, inset=0.045):
    """An empty sign, four times as large: a plate with a line around it."""
    width, height = size[0] * FINE, size[1] * FINE
    picture = Image.new("RGB", (width, height), ground)
    draw = ImageDraw.Draw(picture)
    gap = inset * min(width, height) * 2
    thick = max(int(gap * 0.35), FINE * 2)
    draw.rounded_rectangle((gap, gap, width - gap, height - gap), radius=gap * 1.2, outline=edge, width=thick)
    return picture, draw


def arrow(draw, middle, long, fill, turn=0):
    """An arrow that points to the right, or elsewhere after `turn` degrees."""
    angle = math.radians(turn)
    spin = lambda x, y: (middle[0] + x * math.cos(angle) + y * math.sin(angle), middle[1] - x * math.sin(angle) + y * math.cos(angle))
    thick = long * 0.17
    stroke(draw, [spin(-long / 2, 0), spin(long / 2, 0)], thick, fill)
    stroke(draw, [spin(long * 0.12, -long * 0.36), spin(long / 2, 0), spin(long * 0.12, long * 0.36)], thick, fill)


def finish(name, picture, seed):
    """Makes a drawn sign small and old: enamel with dust, runs of rust from its four
    screws and from its edges."""
    picture = picture.resize((picture.width // FINE, picture.height // FINE), Image.LANCZOS)
    color = np.asarray(picture).astype(np.float64)
    height, width = color.shape[:2]
    size = (width, height)
    x, y = grid(size)
    lumps = (max(2, width // 128), max(2, height // 128))
    color *= (1 + 0.05 * clouds(size, lumps, seed, 3))[..., None]
    color = mix(color, (96, 90, 80), 0.28 * step(0.0, 1.2, clouds(size, lumps, seed + 1, 4)))
    inset = 0.09 * min(width, height)
    rust = np.zeros((height, width))
    for column in (inset, width - inset):
        for row in (inset, height - inset):
            far = np.hypot(x - column, y - row)
            color = mix(color, (150, 152, 150), step(1, 0, far / (0.022 * min(width, height) + 1.5) - 0.6))
            rust += np.exp(-((x - column) / 3.0) ** 2) * np.exp(-np.clip(y - row, 0, None) / (0.25 * height)) * (y >= row - 2)
            rust += 0.8 * np.exp(-((far / 6) ** 2))
    border = np.minimum(np.minimum(x, width - 1 - x), np.minimum(y, height - 1 - y))
    rust += step(0.3, 1.2, clouds(size, (lumps[0] * 6, lumps[1] * 6), seed + 2, 3)) * np.exp(-border / 5)
    color = mix(color, (112, 66, 42), 0.6 * np.clip(rust, 0, 1))
    color *= (0.78 + 0.22 * step(0, 3, border))[..., None]
    color += 1.6 * grain(size, seed + 3)[..., None]
    save(name, color)


def signs():
    """Every sign is a picture of its own, for a thin box with `fit`."""
    # The name of the station: 4 metres by 1.
    picture, draw = board((1024, 256), NIGHT, CREAM)
    write(draw, "LAST TRAIN YARD", (512 * FINE, 128 * FINE), 112 * FINE, CREAM, room=860 * FINE)
    finish("sign-station", picture, 201)

    # Places, 2 metres by a half. The ones with a fuse have its color.
    places = {"pump-room": ("PUMP ROOM", FUSES["blue"]), "crane": ("CRANE YARD", FUSES["yellow"]),
              "bunker": ("BUNKER", FUSES["red"]), "workshop": ("WORKSHOP", None),
              "control-room": ("CONTROL ROOM", None), "exit": ("WAY OUT", None)}
    for number, (name, (text, mark)) in enumerate(places.items()):
        picture, draw = board((512, 128), NIGHT, CREAM, 0.06)
        middle, room = 256 * FINE, 400 * FINE
        if mark:
            draw.rectangle((34 * FINE, 34 * FINE, 62 * FINE, 94 * FINE), fill=mark)
            middle, room = 278 * FINE, 360 * FINE
        write(draw, text, (middle, 64 * FINE), 46 * FINE, CREAM, room=room)
        finish(f"sign-{name}", picture, 210 + 5 * number)

    # Arrows and numbers, half a metre each way.
    for name, turn in (("right", 0), ("left", 180), ("up", 90), ("down", 270)):
        picture, draw = board((256, 256), NIGHT, CREAM)
        arrow(draw, (128 * FINE, 128 * FINE), 136 * FINE, CREAM, turn)
        finish(f"sign-arrow-{name}", picture, 240 + turn)
    for number in "1234":
        picture, draw = board((256, 256), CREAM, NIGHT)
        write(draw, number, (128 * FINE, 128 * FINE), 150 * FINE, NIGHT, 0.19)
        finish(f"sign-{number}", picture, 250 + int(number))

    # Warnings: a black triangle on yellow, as everywhere.
    yellow, black = (226, 180, 40), (28, 28, 30)

    def triangle(text=None):
        picture, draw = board((256, 256), yellow, black)
        corners = [(128 * FINE, 44 * FINE), (222 * FINE, 206 * FINE), (34 * FINE, 206 * FINE)]
        stroke(draw, corners + corners[:1], 15 * FINE, black)
        return picture, draw

    picture, draw = triangle()
    stroke(draw, [(128 * FINE, 104 * FINE), (128 * FINE, 152 * FINE)], 17 * FINE, black)
    stroke(draw, [(128 * FINE, 180 * FINE), (128 * FINE, 181 * FINE)], 18 * FINE, black)
    finish("sign-warning", picture, 260)

    # A train from the front: keep off the track.
    picture, draw = triangle()
    draw.rounded_rectangle((100 * FINE, 106 * FINE, 156 * FINE, 172 * FINE), radius=9 * FINE, fill=black)
    draw.rectangle((109 * FINE, 116 * FINE, 147 * FINE, 138 * FINE), fill=yellow)
    for column in (112, 144):
        draw.ellipse(((column - 5) * FINE, 150 * FINE, (column + 5) * FINE, 160 * FINE), fill=yellow)
        stroke(draw, [(column * FINE, 174 * FINE), (column * FINE, 186 * FINE)], 8 * FINE, black)
    finish("sign-train", picture, 265)

    # Deep water.
    picture, draw = triangle()
    for row in (128, 152, 176):
        half = (row - 44) * 0.42 - 12
        points = [((128 - half + half * 2 * i / 12) * FINE, (row + 6 * math.sin(i * math.pi / 2)) * FINE) for i in range(13)]
        stroke(draw, points, 8 * FINE, black)
    finish("sign-water", picture, 270)

    # A long warning for the edge of a platform or a gate: 2 metres by a half.
    picture, draw = board((512, 128), yellow, black, 0.06)
    write(draw, "KEEP CLEAR", (256 * FINE, 64 * FINE), 46 * FINE, black, room=400 * FINE)
    finish("sign-keep-clear", picture, 275)


# ---------------------------------------------------------------------------------------
# Sky


def sky_dusk():
    """The evening after rain, all around: 2048 by 512. The lower edge is the horizon,
    the middle of the picture is the east, and both ends are the west, where a last strip
    of orange is left. Torn clouds, and a far city whose windows are lit."""
    width, height = 2048, 512
    x, y = grid((width, height))
    up = 1 - y / (height - 1)                         # 0 at the horizon, 1 straight above
    west = np.cos((x / width) * 2 * math.pi) * 0.5 + 0.5           # 0 in the east, 1 in the west
    west = west ** 1.8

    top, middle, low = np.array((22, 32, 58.0)), np.array((52, 70, 104.0)), np.array((96, 112, 140.0))
    color = mix(mix(paint(low, (width, height)), middle, step(0.0, 0.35, up)), top, step(0.25, 1.0, up))
    # The strip of orange, and the pale green-yellow above it.
    band = np.exp(-((up / 0.075) ** 1.6)) * west
    halo = np.exp(-(up / 0.24)) * west
    color = mix(color, (150, 128, 120), 0.55 * halo)
    color = mix(color, (236, 138, 62), 0.9 * band)
    color = mix(color, (250, 190, 110), 0.55 * np.exp(-((up / 0.03) ** 2)) * west)

    # Clouds: long and flat near the horizon, larger above.
    squeeze = 0.35 + 0.65 * up
    layer = clouds((width, height), (10, 7), 301, 5, 0.55)
    flat = clouds((width, height), (8, 22), 302, 4, 0.55)
    shape = layer * squeeze + flat * (1 - squeeze) + 0.25 * np.sin(up * 9 + 2 * clouds((width, height), (4, 2), 303, 2))
    cover = step(-0.1, 0.7, shape) * step(0.02, 0.1, up)
    thick = step(0.4, 1.1, shape)
    cloud = mix(paint((50, 58, 80), (width, height)), (24, 30, 48), thick)
    # Their lower sides still catch the light in the west.
    lit = np.clip(np.roll(shape, -5, axis=0) - shape, 0, 1) * 3
    glow = west * np.exp(-up / 0.3)
    cloud = mix(cloud, (214, 120, 70), np.clip(glow * (0.35 + lit), 0, 0.85))
    cloud = mix(cloud, (90, 100, 128), 0.25 * np.clip(lit, 0, 1) * (1 - glow))
    color = mix(color, cloud, 0.88 * cover)

    # Haze at the horizon, then the city in front of it.
    haze = np.exp(-up / 0.045)
    color = mix(color, mix(paint((84, 96, 120), (width, height)), (196, 124, 80), west), 0.45 * haze)
    dice = np.random.default_rng(304)
    for far, shade, tallest in ((0, (44, 54, 78), 15), (1, (22, 28, 44), 10)):
        column = 0
        roofs = np.zeros(width)
        while column < width:
            wide = int(dice.integers(5, 22))
            tall = dice.uniform(2, tallest) * (0.45 + 0.55 * noise((width, 1), (9, 1), 305 + far)[0, column])
            if dice.random() < 0.06:
                tall *= 1.8                                            # a tower or a chimney
                wide = int(dice.integers(3, 7))
            roofs[column:column + wide] = tall
            column += wide + int(dice.integers(0, 6)) * (dice.random() < 0.3)
        roofs[-8:] = roofs[0]
        house = (height - 1 - y) < roofs[None, :]
        tint = mix(np.array(shade, dtype=np.float64), (70, 48, 44), 0.5 * west)
        color = np.where(house[..., None], tint, color)
        if far:
            # Windows: small, warm, and few.
            lights = (dice.random((height // 3, width // 3)) < 0.12).repeat(3, axis=0).repeat(3, axis=1)
            lights = np.pad(lights, ((0, height - lights.shape[0]), (0, width - lights.shape[1])))
            lights &= np.roll(house, 2, axis=0) & house & np.roll(house, 2, axis=1) & np.roll(house, -2, axis=1)
            lights &= (np.mod(x, 3) < 2) & (np.mod(y, 3) < 2)
            warm = np.where(dice.random((height, width))[..., None] < 0.8, (255, 196, 110), (170, 200, 255))
            color = np.where(lights[..., None], warm * 0.85, color)
    color += 1.2 * grain((width, height), 306)[..., None]
    save("sky-dusk", color)


def main():
    FOLDER.mkdir(parents=True, exist_ok=True)
    concrete_wall()
    concrete_floor()
    brick_dark()
    plaster_green()
    gravel()
    asphalt_wet()
    planks_old()
    metal_sheet()
    metal_plate()
    metal_painted()
    duct()
    container("container-blue", (44, 86, 128), 310, 0.0)
    container("container-rust", (112, 66, 50), 320, 0.08)
    stripes()
    fence()
    grate()
    glass_dirty()
    water()
    lamp("lamp-warm", (255, 206, 138))
    lamp("lamp-blue", (96, 160, 255))
    lamp("lamp-yellow", (255, 204, 48))
    lamp("lamp-red", (255, 64, 46))
    lamp("lamp-green", (84, 232, 116))
    signs()
    sky_dusk()


if __name__ == "__main__":
    main()
