# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the three fuses that players carry to the sockets: fuse-blue.blend, fuse-yellow.blend
and fuse-red.blend. Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/fuses.py

A fuse is 0.35 m wide and 0.6 m high: a glass tube with a core that glows in its color, between
two metal caps, with a handle on top. Its origin is in the middle of its bottom.
"""

import sys

sys.dont_write_bytecode = True
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import BLUE, BRASS, DARK, RED, STEEL, YELLOW, Model, darker  # noqa: E402


def fuse(name, color):
    new = Model(f"fuse-{name}")
    # The caps, each with a band in the color of the fuse.
    new.turned((0, 0, 0), (0, 0, 1), [(0, 0), (0.15, 0), (0.172, 0.02), (0.172, 0.1), (0.14, 0.12), (0, 0.12)], STEEL, sides=12)
    new.turned((0, 0, 0), (0, 0, 1), [(0.174, 0.035), (0.174, 0.085)], darker(color, 0.8), sides=12, wear=0.4)
    new.turned((0, 0, 0), (0, 0, 1), [(0, 0.44), (0.14, 0.44), (0.172, 0.46), (0.172, 0.52), (0.15, 0.54), (0, 0.54)], STEEL, sides=12)
    new.turned((0, 0, 0), (0, 0, 1), [(0.174, 0.47), (0.174, 0.51)], darker(color, 0.8), sides=12, wear=0.4)
    # The core glows, and the glass around it is seen through.
    glow = new.glow("core", color, 1.6, base=color)
    new.turned((0, 0, 0), (0, 0, 1), [(0.03, 0.12), (0.065, 0.2), (0.065, 0.36), (0.03, 0.44)], color, glow, sides=8, wear=0)
    new.tube((0, 0, 0.12), (0, 0, 0.44), 0.018, BRASS, sides=5, ends=False, wear=0)
    glass = new.glass("glass", color, 0.28)
    new.turned((0, 0, 0), (0, 0, 1), [(0.125, 0.12), (0.125, 0.44)], color, glass, sides=12, wear=0)
    # Four bars keep the glass whole when the fuse is thrown.
    for x, y in ((0.148, 0), (0, 0.148), (-0.148, 0), (0, -0.148)):
        new.tube((x, y, 0.11), (x, y, 0.45), 0.011, DARK, sides=5, ends=False)
    # The handle.
    new.pipe([(-0.09, 0, 0.53), (-0.09, 0, 0.565), (-0.07, 0, 0.586), (0.07, 0, 0.586), (0.09, 0, 0.565), (0.09, 0, 0.53)],
             0.014, DARK, sides=6)
    new.save(reach=0.12, strength=0.6, wear=0.5, grain=9.0)


fuse("blue", BLUE)
fuse("yellow", YELLOW)
fuse("red", RED)
