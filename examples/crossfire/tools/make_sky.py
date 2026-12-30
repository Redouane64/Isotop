#!/usr/bin/env python3
"""Draws textures/desert-sky.png: a desert with towers of red rock, once around
the horizon, under a blue sky with thin clouds.

The land is a real shape: `land` gives its height at every place. Each column of
the picture looks along it from the middle of the map, and the sun of the map
lights what it meets. So all sunny sides and shadows agree with the map.

The picture is 360 degrees wide and 90 degrees high. Its middle is where `facing`
is 0, and facing 90 is a quarter to the left of that. It takes a minute, and
needs numpy and Pillow.
"""

from pathlib import Path

import numpy as np
from PIL import Image

WIDTH, HEIGHT = 2048, 512
FINER = 3  # The land is drawn this many times larger, for smooth edges.
SEEN = 45  # The land and the painted sky end at this many degrees up.
EYE = 12.0  # Meters above the desert.

# These are `sun direction`, `horizon` and `top` in maps/start.map.
SUN = -np.array([-0.42, 0.52, -0.74])
GROUND = np.array([194, 162, 150.0])
TOP = np.array([42, 112, 200.0])

LOW_SKY = np.array([142, 196, 238.0])
HAZE = np.array([176, 178, 196.0])
CLOUD = np.array([250, 251, 255.0])
SUNLIGHT = np.array([1.36, 1.25, 1.12])
SHADE = np.array([0.52, 0.51, 0.59])

# Facing, distance and radius along and across the view, height, how much the
# middle stands above the ends, and how far the rubble reaches, as a part of the
# height. Degrees and meters. The first eight are those of the original map: seen
# from its front building they stand behind the bunker and to the right of it.
ROCKS = [
    (-84, 1050, 150, 260, 530, 0.12, 0.5),
    (-109, 1000, 130, 135, 430, 0.3, 0.5),
    (-61, 1500, 200, 170, 480, 0.3, 0.5),
    (-131, 950, 85, 78, 420, 0.3, 0.55),
    (-153, 1900, 60, 62, 430, 0.1, 0.45),
    (-160, 1700, 80, 88, 500, 0.25, 0.4),
    (-169, 1900, 55, 58, 480, 0.4, 0.45),
    (-185, 1050, 140, 130, 460, 0.25, 0.6),
    (-200, 1500, 200, 180, 400, 0.15, 0.6),
    (-216, 3200, 90, 80, 520, 0.3, 0.5),
    (-222, 3600, 120, 190, 560, 0.1, 0.5),
    (-238, 1700, 80, 85, 430, 0.25, 0.6),
    (-252, 2400, 200, 310, 480, 0.05, 0.6),
    (-271, 1500, 60, 52, 410, 0.3, 0.6),
    (-279, 1600, 90, 80, 340, 0.2, 0.7),
    (-296, 3400, 200, 420, 600, 0.05, 0.5),
    (-313, 1250, 130, 140, 420, 0.25, 0.65),
    (-326, 2600, 60, 55, 510, 0.3, 0.5),
    (-333, 2800, 90, 100, 470, 0.15, 0.5),
    (-350, 1450, 120, 170, 370, 0.1, 0.7),
    (-366, 2500, 60, 60, 520, 0.4, 0.45),
    (-376, 1800, 160, 130, 440, 0.3, 0.6),
    (-394, 3600, 200, 330, 560, 0.05, 0.5),
    (-404, 2200, 70, 62, 470, 0.3, 0.5),
]

random = np.random.default_rng(1998)


def smooth(low, high, x):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def make_noise(size=1024, fall=1.5, lowest=4, long=1.0):
    """A square of noise that repeats after its size. It spreads around 0 by 1."""
    line = np.fft.fftfreq(size) * size
    y, x = np.meshgrid(line, line, indexing="ij")
    far = np.hypot(x * long, y)
    strength = np.where(far >= lowest, np.maximum(far, 1) ** -fall, 0)
    noise = np.fft.ifft2(np.fft.fft2(random.normal(size=(size, size))) * strength).real
    return (noise / noise.std()).astype(np.float32)


NOISE = make_noise()
STREAKS = make_noise(lowest=2, long=7, fall=1.75)


def at(noise, x, y):
    """The noise at any place, blended between its points."""
    size = len(noise)
    column, row = np.floor(x), np.floor(y)
    s, t = (x - column).astype(np.float32), (y - row).astype(np.float32)
    left, above = column.astype(np.int64) % size, row.astype(np.int64) % size
    right, below = (left + 1) % size, (above + 1) % size
    upper = noise[above, left] * (1 - s) + noise[above, right] * s
    return upper * (1 - t) + (noise[below, left] * (1 - s) + noise[below, right] * s) * t


def cracks(x, y, size):
    """From 0 in deep cracks to 1: thin lines that wander, `size` meters apart."""
    wide = 1024 / 14 / size  # Points of the noise in a meter.
    return np.clip(np.abs(at(NOISE, x * wide + 300, y * wide)) * 1.8, 0, 1)


def land(x, y):
    """The height of the desert at a place, and how much of it is bare rock."""
    far = np.hypot(x, y)
    facing = np.arctan2(y, x)
    # The plain rises towards the rocks, most behind the bunker.
    rise = 0.10 + 0.045 * np.cos(facing + np.radians(100))
    plain = rise * 900 * smooth(60, 1500, far) + 0.012 * far
    hills = at(NOISE, x * 0.09, y * 0.09)
    plain += hills * 9 * smooth(150, 900, far)
    plain += at(NOISE, x * 0.8, y * 0.8) * 1.0 * smooth(80, 600, far)

    height, bare = plain.copy(), np.zeros_like(plain)
    for i, (toward, distance, deep, wide, top, middle, rubble) in enumerate(ROCKS):
        toward = np.radians(toward)
        along = x * np.cos(toward) + y * np.sin(toward) - distance
        side = -x * np.sin(toward) + y * np.cos(toward)
        reach = max(deep, wide) + top * rubble * 1.6 + 60
        here = np.nonzero(np.hypot(along, side) < reach)
        if len(here[0]) == 0:
            continue
        a, b, px, py = along[here], side[here], x[here], y[here]
        # Meters outside the foot of the cliffs. Big bays, buttresses and cracks
        # reach all the way up, so that the walls have folds.
        shape = (np.abs(a / deep) ** 2.6 + np.abs(b / wide) ** 2.6) ** (1 / 2.6)
        size = min(deep, wide)
        out = (shape - 1) * size
        out += at(NOISE, px * 0.22 + 97 * i, py * 0.22) * size * 0.24
        out += 60 * smooth(1.1, 1.5, shape)  # No splinters around the rock.
        big, small = cracks(px, py, 62), cracks(px + 500, py, 21)
        out += 15 * (1 - big) ** 2 + 5 * (1 - small) ** 2
        out += at(NOISE, px * 1.9, py * 1.9) * 1.6

        # The top is broken into blocks of different heights.
        blocks = at(NOISE, px * 0.33 + 41 * i, py * 0.33 + 500)
        blocks = (np.floor(blocks * 2) + smooth(0.8, 1, blocks * 2 % 1)) / 2
        fall = smooth(0.15, 1.0, shape + 0.12 * at(NOISE, px * 0.5, py * 0.5 + 200)) * 3
        fall = (np.floor(fall) + smooth(0.6, 1, fall % 1)) / 3
        crown = 1 - middle * fall + 0.05 * np.clip(blocks, -2, 1.5)
        crown -= 0.05 * (1 - big) ** 2
        # From below: rubble, a cliff, a ledge, a cliff that leans back, the top.
        steep = top * crown
        wall = 0.34 + 0.38 * smooth(0, -13, out) + 0.05 * smooth(-13, -24, out)
        wall += 0.17 * smooth(-24, -36, out) + 0.06 * smooth(-36, -size * 0.8, out)
        slope = np.clip(1 - np.maximum(out, 0) / (top * rubble), 0, 1)
        fans = 1 + 0.22 * at(NOISE, px * 0.45, py * 0.45) * smooth(0, 60, out)
        foot = 0.34 * slope**1.7 * fans
        foot += 0.006 * at(NOISE, px * 3.1, py * 3.1) * smooth(0, 0.2, slope)
        raised = plain[here] + np.where(out < 0, steep * wall, top * foot * crown)
        higher = raised > height[here]
        height[here] = np.where(higher, raised, height[here])
        # Rubble has less than half, so that `paint` can tell it from cliffs.
        rock = smooth(6, -4, out) + slope * 0.45 * (out > 0)
        bare[here] = np.where(higher, rock, bare[here])
    return height, np.clip(bare, 0, 1)


def look():
    """What each point of the finer picture meets: place, distance and height."""
    across, rows = WIDTH * FINER, HEIGHT * SEEN // 90 * FINER
    facing = np.pi - (np.arange(across) + 0.5) / across * 2 * np.pi
    steps = np.geomspace(60, 7000, 3600)
    up = np.tan(np.radians((np.arange(rows) + 0.5) / rows * SEEN))
    distance = np.full((rows, across), np.inf)
    for first in range(0, across, 256):
        some = facing[first : first + 256, None]
        height, _ = land(np.cos(some) * steps, np.sin(some) * steps)
        rise = np.maximum.accumulate((height - EYE) / steps, axis=1)
        for i, line in enumerate(rise):
            after = np.searchsorted(line, up)
            hit = after < len(steps)
            n = np.maximum(after[hit], 1)
            low, high = line[n - 1], line[n]
            share = np.clip((up[hit] - low) / np.maximum(high - low, 1e-9), 0, 1)
            distance[hit, first + i] = steps[n - 1] + (steps[n] - steps[n - 1]) * share
    row, column = np.nonzero(np.isfinite(distance))
    far = distance[row, column]
    around = facing[column]
    place = np.cos(around) * far, np.sin(around) * far
    return (rows, across), (row, column), place, far, EYE + up[row] * far


def paint(place, far, z):
    """The color of the land at these places, in the light of the sun and in haze."""
    x, y = place
    ground, bare = land(x, y)
    gap = np.maximum(far * 0.0012, 0.8)
    slope_x = (land(x + gap, y)[0] - land(x - gap, y)[0]) / (2 * gap)
    slope_y = (land(x, y + gap)[0] - land(x, y - gap)[0]) / (2 * gap)
    long = np.sqrt(slope_x**2 + slope_y**2 + 1)
    sun = SUN / np.linalg.norm(SUN)
    facing_sun = (sun[2] - slope_x * sun[0] - slope_y * sun[1]) / long
    flat = 1 / long

    # Is something between this place and the sun? Close to it, a soft edge.
    lit = np.ones_like(far)
    for step in np.geomspace(9, 700, 26):
        above = land(x + sun[0] * step, y + sun[1] * step)[0] - (z + sun[2] * step)
        lit = np.minimum(lit, 1 - smooth(-0.03 * step, 0.03 * step, above - 3))

    # Rock in layers, which bend a little, with dark stains that run down.
    bend = at(NOISE, x * 0.12, y * 0.12) * 9
    level = z + bend
    layers = at(NOISE, level * 2.3, np.full_like(level, 77)) * 0.55
    layers += at(NOISE, level * 7.0, np.full_like(level, 311)) * 0.45
    stains = at(NOISE, (x + y) * 1.7, (x - y) * 1.7 + z * 0.05)
    stains = 0.6 * stains + 0.4 * at(NOISE, (x + y) * 5, (x - y) * 5 + z * 0.4)
    grain = at(NOISE, (x + y) * 2.7 + 50, z * 2.7 + (x - y))
    rock = np.array([182, 116, 102.0]) + layers[:, None] * np.array([17, 15, 14.0])
    rock = rock + grain[:, None] * np.array([10, 9, 9.0])
    rock *= (1 - 0.3 * smooth(0.1, 1.9, stains))[:, None]
    pale = smooth(0.9, 2.0, at(NOISE, level * 1.1, np.full_like(level, 600)))
    rock += (np.array([212, 164, 146.0]) - rock) * (pale * 0.5)[:, None]
    deep = np.minimum(cracks(x, y, 62) * 1.5, cracks(x + 500, y, 21) * 1.2 + 0.25)
    rock *= (0.5 + 0.5 * np.clip(deep, 0, 1))[:, None]

    # Sand with stones, bushes and paler places. Rubble is as red as its rock.
    spots = at(NOISE, x * 0.35, y * 0.35)
    stones = at(NOISE, x * 2.2, y * 2.2) * smooth(2500, 500, far)
    sand = np.array([166, 138, 128.0]) + spots[:, None] * np.array([8, 9, 9.0])
    sand = sand + stones[:, None] * 9
    bushes = smooth(1.3, 2.1, at(NOISE, x * 1.5 + 70, y * 1.5)) * smooth(3500, 900, far)
    sand += (np.array([118, 102, 88.0]) - sand) * (bushes * 0.55)[:, None]
    rubble = np.array([164, 118, 104.0]) + (grain + stones)[:, None] * 13
    red = smooth(0, 0.3, bare)[:, None]
    wall = smooth(0.42, 0.7, bare)[:, None]
    color = sand + (rubble - sand) * red
    color += (rock - color) * wall

    direct = np.clip(facing_sun, 0, 1) * lit
    light = SHADE * (0.62 + 0.5 * flat)[:, None] + SUNLIGHT * 0.78 * direct[:, None]
    # Sunny ground and rocks shine back at walls, most from the west. It gives
    # those in the shade a brighter and a darker side.
    west = np.clip(0.3 + (slope_x * 0.94 + slope_y * 0.34) / long, 0, 1.2)
    light = light + np.array([0.40, 0.33, 0.29]) * (west * (1 - flat))[:, None]
    color = color * light
    haze = 1 - np.exp(-np.maximum(far - 500, 0) / 5200)
    return color + (HAZE - color) * haze[:, None]


def clouds():
    """How thick they are: long thin streaks, which the wind has pulled apart."""
    up = ((HEIGHT - 0.5 - np.arange(HEIGHT)) / HEIGHT * 90)[:, None]
    across = (np.arange(WIDTH) / WIDTH * 1024)[None, :]
    # The noise repeats after 1024, so twice around is seamless.
    column, row = np.broadcast_arrays(across, up)
    bent = 26 * np.sin(across / 1024 * 2 * np.pi * 3)
    bent = bent + 10 * np.sin(across / 1024 * 2 * np.pi * 7 + 1)
    wisps = at(STREAKS, column * 2, row * 11 + bent)
    wisps += 0.5 * at(STREAKS, column * 5 + 90, row * 30 + bent * 2)
    fields = at(NOISE, column, row * 5 + 400)
    thick = smooth(0.1, 2.6, wisps + fields * 0.55)
    return thick * smooth(1, 12, up) * (1 - 0.8 * smooth(35, 62, up))


def main():
    middle = ((HEIGHT - 0.5 - np.arange(HEIGHT)) / HEIGHT * 90)[:, None]
    # Blue down to the land. Above, the colors of the map's sky and its sun show.
    blue = LOW_SKY + (TOP - LOW_SKY) * smooth(-6, 42, middle)[..., None]
    veil = 1 - smooth(28, SEEN, middle)
    share = clouds() * 0.85
    alpha = share + veil * (1 - share)
    weight = (share / np.maximum(alpha, 1e-6))[..., None]
    color = blue + (CLOUD - blue) * weight

    shape, seen, place, far, z = look()
    parts = np.array_split(np.arange(len(far)), 24)
    drawn = np.concatenate([paint([p[i] for p in place], far[i], z[i]) for i in parts])
    fine = np.zeros((*shape, 4))
    fine[seen] = np.column_stack([drawn, np.ones(len(drawn))])
    rows = shape[0] // FINER
    small = fine.reshape(rows, FINER, WIDTH, FINER, 4).mean(axis=(1, 3))[::-1]
    lower = slice(HEIGHT - rows, HEIGHT)
    land_share = small[..., 3:]
    color[lower] = color[lower] * (1 - land_share) + small[..., :3]
    alpha = np.broadcast_to(alpha, (HEIGHT, WIDTH)).copy()
    alpha[lower] += (1 - alpha[lower]) * land_share[..., 0]
    # The lowest row is all that is seen below the horizon.
    ends = (1 - smooth(0, 3.5, middle))[..., None]
    color += (GROUND - color) * ends

    pixels = np.dstack([color, alpha * 255])
    picture = Image.fromarray(np.clip(pixels + 0.5, 0, 255).astype(np.uint8), "RGBA")
    path = Path(__file__).resolve().parent.parent / "textures" / "desert-sky.png"
    picture.save(path, optimize=True)


if __name__ == "__main__":
    main()
