"""Makes the pictures of sprites and marks: python3 examples/showcase/textures/marks.py

Each is white or dark on a see-through ground, 64 or 128 pixels wide."""

import math
import random
import struct
import zlib
from pathlib import Path

FOLDER = Path(__file__).parent


def save(name, size, pixel):
    """`pixel` gets the distance from the middle, 1 at the edge, and the angle."""
    rows = []
    for y in range(size):
        row = bytearray([0])
        for x in range(size):
            right, down = (2 * x + 1) / size - 1, (2 * y + 1) / size - 1
            color = pixel(math.hypot(right, down), math.atan2(down, right), right, down)
            row += bytes(round(255 * min(max(part, 0), 1)) for part in color)
        rows.append(bytes(row))

    def chunk(kind, data):
        end = struct.pack(">I", zlib.crc32(kind + data))
        return struct.pack(">I", len(data)) + kind + data + end

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    data = zlib.compress(b"".join(rows), 9)
    file = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", data) + chunk(b"IEND", b"")
    (FOLDER / f"{name}.png").write_bytes(file)


def waves(seed, strength):
    """An uneven edge, which closes around the circle."""
    numbers = random.Random(seed)
    parts = [(n, numbers.uniform(0, math.tau), numbers.uniform(0.3, 1) / n**0.5) for n in range(2, 14)]
    return lambda angle: 1 + strength * sum(part * math.sin(n * angle + at) for n, at, part in parts)


def glow(far, angle, right, down):
    return 1, 1, 1, max(1 - far, 0) ** 2.2


edge_of_hole = waves(1, 0.07)
edge_of_dent = waves(2, 0.02)
edge_of_scorch = waves(3, 0.12)


def hole(far, angle, right, down):
    """Broken stone: dark inside, and a pale rim."""
    far /= 0.75 * edge_of_hole(angle)
    shade = 0.03 if far < 0.4 else 0.62 - 0.25 * far
    return shade, shade * 0.97, shade * 0.92, (1 - far) * 6


def hole_metal(far, angle, right, down):
    """A dent with a small hole, and bare metal around it that catches light from above."""
    far /= 0.6 * edge_of_dent(angle)
    shade = 0.03 if far < 0.35 else 0.6 + 0.35 * down
    return shade, shade, shade * 1.05, (1 - far) * 6


def scorch(far, angle, right, down):
    far /= 0.85 * edge_of_scorch(angle)
    return 0.05, 0.04, 0.035, 0.95 * max(1 - far, 0) ** 0.8


def sign(far, angle, right, down):
    """A yellow triangle with a black edge and a flash of lightning."""
    inside = min((0.8 - down) / 1.0, (down + 0.9 - 1.9 * abs(right)) / 2.15)
    x, y = right / 0.42, (down - 0.18) / 0.55
    upper = -1 < y < 0.15 and abs(x - (-0.15 - 0.45 * y)) < 0.22 + 0.18 * (y + 1)
    lower = -0.1 < y < 1 and abs(x - (0.18 - 0.45 * y)) < 0.34 * (1 - y)
    color = (0.06, 0.06, 0.06) if inside < 0.07 or upper or lower else (0.95, 0.72, 0.08)
    return *color, inside * 60


save("glow", 64, glow)
save("hole", 64, hole)
save("hole_metal", 64, hole_metal)
save("scorch", 128, scorch)
save("danger", 128, sign)
