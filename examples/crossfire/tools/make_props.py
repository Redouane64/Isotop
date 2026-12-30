"""Make the textures of the window panes, supply crates and sandbags, and the
sound of a knock. Prints the lines of the map with these props.

Needs numpy and Pillow. Paste the output over the same section of maps/start.map.
"""
import math
from pathlib import Path
import wave

import numpy as np
from PIL import Image

PROJECT = Path(__file__).resolve().parents[1]
rng = np.random.default_rng(7)


def noise(size, cells):
    """Smooth noise from -1 to 1 that repeats at the edges."""
    grid = rng.uniform(-1, 1, (cells, cells))
    at = np.arange(size) * cells / size
    low = at.astype(int)
    t = at - low
    t = t * t * (3 - 2 * t)
    high = (low + 1) % cells
    rows = grid[low] * (1 - t)[:, None] + grid[high] * t[:, None]
    return rows[:, low] * (1 - t) + rows[:, high] * t


def save(name, rgb):
    Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8)).save(PROJECT / f'textures/{name}.png', optimize=True)


def glass(size=128):
    y, x = np.mgrid[:size, :size] / size
    streaks = np.clip(np.sin((x + y) * 2 * math.pi * 2 + noise(size, 4)), 0, 1) ** 6
    alpha = 40 + 40 * streaks + 8 * noise(size, 16)
    save('window-glass', np.dstack([np.full_like(x, 196) + 30 * streaks, np.full_like(x, 220), np.full_like(x, 222), alpha]))


def boards(size, count, across, along):
    """Rough boards from left to right."""
    wood = np.zeros((size, size))
    v = np.arange(size)
    for i in range(count):
        rows = slice(i * size // count, (i + 1) * size // count)
        wood[rows] = rng.uniform(-14, 14)
    grain = np.repeat(rng.normal(0, 1, (size, along)), size // along, 1)
    grain = (grain + np.roll(grain, 1, 0) + np.roll(grain, size // along // 2, 1)) * across
    edge = np.minimum(v % (size / count), size / count - v % (size / count))
    wood += grain + 10 * noise(size, 5) - np.clip(3.5 - edge, 0, 3.5)[:, None] * 22
    return wood


def tinted(light, color):
    return np.asarray(color) * (1 + light[:, :, None] / 120)


def crate(size=256):
    save('crate-boards', tinted(boards(size, 6, 5, 8), (128, 98, 62)))
    save('crate-beam', tinted(boards(size, 2, 5, 8), (150, 117, 75)))


def burlap(size=128):
    y, x = np.mgrid[:size, :size]
    weave = np.sin(x * 2 * math.pi / 4) * np.sin(y * 2 * math.pi / 4)
    threads = rng.normal(0, 1, size)[:, None] + rng.normal(0, 1, size)[None]
    light = 16 * weave + 7 * threads + 20 * noise(size, 5) + 9 * noise(size, 11) + rng.normal(0, 4, (size, size))
    save('burlap', tinted(light, (112, 94, 62)))


def knock(rate=22050):
    t = np.arange(int(rate * 0.22)) / rate
    sound = sum(np.sin(2 * math.pi * hertz * t) * np.exp(-t * fade) for hertz, fade in [(140, 28), (322, 45), (560, 70)])
    sound += rng.normal(0, 0.6, t.size) * np.exp(-t * 220)
    sound *= np.minimum(1, t * 2000) * np.linspace(1, 0, t.size)
    with wave.open(str(PROJECT / 'sounds/knock.wav'), 'wb') as file:
        file.setparams((1, 2, rate, 0, 'NONE', None))
        file.writeframes((sound / abs(sound).max() * 0.6 * 32767).astype('<i2').tobytes())


def triple(values):
    return ' '.join(f'{round(v, 3):g}' for v in values)


def shape(kind, middle, size, angle, rest):
    """One that is turned around a point: `middle` is already where it ends up."""
    low, high = ([m + sign * s / 2 for m, s in zip(middle, size)] for sign in (-1, 1))
    turn = f' turn {angle:g}' if angle else ''
    print(f'{kind} min {triple(low)}  max {triple(high)}  {rest}{turn}')


def around(x, y, angle, dx, dy):
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    return x + dx * c - dy * s, y + dx * s + dy * c


def pane(name, low, high):
    print(f'entity fragile  name {name}')
    print(f'box min {triple(low)}  max {triple(high)}  texture window-glass tile 1.5  entity {name}')


def supply_crate(name, x, y, floor, angle, size=1.0, holds=''):
    """Boards behind a frame of beams: posts between two rims."""
    beam, inset = 0.1 * size, 0.03 * size
    print(f'entity fragile  name {name}  speed 9' + (f'  holds "{holds}"' if holds else ''))
    inside = size - 2 * inset
    shape('box', (x, y, floor + size / 2), (inside, inside, size - 2 * beam), angle, f'texture crate-boards fit entity {name}')
    for z in (beam / 2, size - beam / 2):
        shape('box', (x, y, floor + z), (size, size, beam), angle, f'texture crate-boards tile {size:g} entity {name}')
    for dx, dy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
        at = around(x, y, angle, dx * (size - beam) / 2, dy * (size - beam) / 2)
        shape('box', (*at, floor + size / 2), (beam, beam, size - 2 * beam), angle, f'texture crate-beam tile {size:g} entity {name}')


def sandbags(left, right, y, floor, rows=4):
    """A wall along x. Every second row is moved by half a bag, as bricks are."""
    height, depth, step = 0.31, 0.46, 0.25
    count = max(1, round((right - left) / 0.78))
    for row in range(rows):
        # Half bags at both ends of every second row.
        cuts = [left + (right - left) * i / count for i in range(count + 1)]
        if row % 2:
            cuts = [left] + [(a + b) / 2 for a, b in zip(cuts, cuts[1:])] + [right]
        for a, b in zip(cuts, cuts[1:]):
            angle = round(rng.uniform(-5, 5))
            x, length = (a + b) / 2, b - a + 0.05
            back, z = y + rng.uniform(-0.03, 0.03), floor + step * row + height / 2 - rng.uniform(0.01, 0.03)
            end = 0.14
            style = 'texture burlap tile 0.6  along x  sides 14  '
            shape('cylinder', (x, back, z), (length - 2 * end, depth, height), angle, style)
            for way in (0, 180):
                side = (1 if way == 0 else -1) * (length - end) / 2
                at = around(x, back, angle, side, 0)
                shape('cylinder', (*at, z), (end, depth, height), angle + way, style + 'top 0.62 ')


glass()
crate()
burlap()
knock()

print('# ======== Windows, supply crates and sandbags, made by tools/make_props.py ========')
for i, (a, b) in enumerate([(14.73, 17.07), (17.07, 19.41), (-23.471, -20.42), (-16.969, -13.918)], 1):
    pane(f'front-pane-{i}', (a, -1.442, 8.778), (b, -1.412, 11.076))
pane('west-pane-1', (-16.367, 11.479, 8.778), (-16.337, 13.8175, 11.076))
pane('west-pane-2', (-16.367, 13.8175, 8.778), (-16.337, 16.156, 11.076))
pane('east-pane-1', (13.105, 14.518, 8.778), (15.4435, 14.548, 11.076))
pane('east-pane-2', (15.4435, 14.518, 8.778), (17.782, 14.548, 11.076))

for side, x in (('west', -15.6), ('east', 15.6)):
    way = 1 if side == 'west' else -1
    supply_crate(f'rear-{side}-1', x, -63.1, 0.813, 4 * way, 1.0, f'rear-{side}-3')
    supply_crate(f'rear-{side}-2', x + 0.02 * way, -64.27, 0.813, -5 * way, 1.0)
    supply_crate(f'rear-{side}-3', x, -63.15, 1.813, 17 * way, 0.8)
supply_crate('alley-1', -12.1, 38.1, 4.064, 0, 1.1, 'alley-3')
supply_crate('alley-2', -13.45, 38.0, 4.064, 12, 1.0)
supply_crate('alley-3', -12.05, 38.1, 5.164, -14, 0.8)
supply_crate('store-1', 7.6, 13.5, 4.47, 7, 1.1)
supply_crate('store-2', 8.85, 13.6, 4.47, -8, 0.8)
supply_crate('upstairs-1', -25.0, 29.0, 8.128, -6, 1.0)

for left, right in ((5.72, 7.29), (0.63, 1.6), (-1.6, -0.63)):
    sandbags(left, right, -7.86, 8.128)
