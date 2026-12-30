#!/usr/bin/env python3
"""Draws textures/desert-sky.png: mesas in haze under thin clouds, once around the
horizon. The renderer adds the colors of the sky behind it, and the sun.

The picture is 360 degrees wide and 90 degrees high. Everything in it repeats
after its width, so that it has no seam. Needs numpy and Pillow.
"""

from pathlib import Path

import numpy as np
from PIL import Image

WIDTH, HEIGHT = 2048, 512
FINER = 4  # The mesas are drawn this many times larger, for smooth edges.
HAZE = np.array([236, 219, 194.0])  # `horizon` of the sky in maps/start.map.
CLOUD = np.array([255, 249, 240.0])
random = np.random.default_rng(1998)


def smooth(low, high, x):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def waves(count, lowest, highest, fall):
    """Noise from -1 to 1 along `count` points, which repeats after them."""
    x = np.arange(count) / count * 2 * np.pi
    result = np.zeros(count)
    for frequency in range(lowest, highest):
        size = frequency ** -fall
        result += size * np.sin(frequency * x + random.uniform(0, 2 * np.pi))
    return result / np.abs(result).max()


def mesas(count, height, width):
    """The skyline in degrees: worn tops, cliffs and slopes of rubble below."""
    across = WIDTH * FINER
    angle = np.arange(across) / across * 360
    ragged = waves(across, 20, 400, 0.9)
    worn = waves(across, 6, 160, 0.9)
    line = 0.3 + 0.25 * waves(across, 3, 40, 1.0)
    for i in range(count):
        middle = (i + random.uniform(0, 1)) * 360 / count
        half = width * random.uniform(0.12, 1.2)
        top = height * random.uniform(0.35, 1.0)
        side = (angle - middle + 180) % 360 - 180
        lean = side / half * random.uniform(-0.12, 0.12)
        # Each end has its own cliff: some are steep, and some have worn down.
        far = np.abs(side) + ragged * 0.9
        ends = np.where(side < 0, *random.uniform(0.25, 1.6, 2))
        cliff = 1 + lean + 0.09 * worn - 0.5 * smooth(half, half + ends, far)
        ledge = half * random.uniform(0.3, 0.9)
        cliff -= random.uniform(0, 0.2) * smooth(ledge, ledge + ends, far + side * 0.3)
        rubble = 1 - np.clip((far - half) / (top * 2.2), 0, 1)
        line = np.maximum(line, top * cliff * rubble ** 1.6)
    return line


def clouds():
    """How thick they are, seen from below: a flat layer with long streaks."""
    size = 1024
    y, x = np.meshgrid(np.fft.fftfreq(size) * size, np.fft.fftfreq(size) * size, indexing="ij")

    def layer(long, fall):
        distance = np.hypot(x * long, y)
        distance[0, 0] = 1
        noise = np.fft.fft2(random.normal(size=(size, size))) * distance ** -fall
        noise[0, 0] = 0
        noise = np.fft.ifft2(noise).real
        return noise / noise.std()

    streaks = layer(5, 1.9) + 0.7 * layer(1.5, 2.2)
    up = np.radians((HEIGHT - 0.5 - np.arange(HEIGHT)) / HEIGHT * 90)[:, None]
    around = (np.arange(WIDTH) + 0.5) / WIDTH * 2 * np.pi
    # The layer is one unit up, and a sphere, so that its horizon is not endless.
    far = 1 / np.tan(up + 0.09) * 150
    column, row = far * np.cos(around) % size, far * np.sin(around) % size
    left, above = column.astype(int), row.astype(int)
    s, t = column - left, row - above
    at = lambda dx, dy: streaks[(above + dy) % size, (left + dx) % size]
    thick = (at(0, 0) * (1 - s) + at(1, 0) * s) * (1 - t)
    thick += (at(0, 1) * (1 - s) + at(1, 1) * s) * t
    return smooth(-0.2, 3.2, thick) * smooth(0.06, 0.4, up)


def main():
    color = np.broadcast_to(CLOUD, (HEIGHT, WIDTH, 3)).copy()
    alpha = clouds() * 0.8
    up = (HEIGHT - (np.arange(HEIGHT * FINER) + 0.5) / FINER)[:, None] / HEIGHT * 90
    middle = (HEIGHT - 0.5 - np.arange(HEIGHT))[:, None] / HEIGHT * 90

    def cover(new, share):
        nonlocal alpha, color
        after = share + alpha * (1 - share)
        weight = (share / np.maximum(after, 1e-6))[..., None]
        color, alpha = color + (new - color) * weight, after

    # From far to near: each row has more color, and haze lies at its feet.
    for count, height, width, rock, clear in [
        (11, 6.8, 8.0, (186, 142, 122), 0.42),
        (9, 4.8, 7.0, (166, 104, 80), 0.62),
        (7, 2.8, 9.0, (142, 82, 58), 0.8),
    ]:
        line = mesas(count, height, width)
        inside = (up < line).reshape(HEIGHT, FINER, WIDTH, FINER).mean(axis=(1, 3))
        # Layers of rock, and gullies in the cliffs.
        gullies = waves(WIDTH, 40, 300, 0.7)[None, :] * 9 * clear
        layers = np.sin(middle * 5 + waves(WIDTH, 2, 30, 0.8)[None, :] * 3) * 4 * clear
        shade = np.array(rock) + (gullies + layers)[..., None]
        seen = clear * (0.25 + 0.75 * smooth(0, height * 0.75, middle))[..., None]
        cover(HAZE + (shade - HAZE) * seen, inside)
    # The ground of the desert ends in haze, which has the color of the horizon.
    cover(HAZE, np.broadcast_to(1 - smooth(-0.3, 1.6, middle), alpha.shape))

    pixels = np.dstack([color, alpha * 255])
    picture = Image.fromarray(np.clip(pixels + 0.5, 0, 255).astype(np.uint8), "RGBA")
    path = Path(__file__).resolve().parent.parent / "textures" / "desert-sky.png"
    picture.save(path, optimize=True)


if __name__ == "__main__":
    main()
