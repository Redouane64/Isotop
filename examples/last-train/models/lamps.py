# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes the lamps: lamp-post.blend (5 m, with a warm light), lamp-post-dark.blend (3.6 m, for
the lamps that the map switches), lamp-wall.blend and lamp-water.blend.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/lamps.py

A post has its origin where it stands, and its head reaches 0.5 m to the front, which is -Y.
The head of the dark one is a hood, open below: the map's own lamp, a box from 0.06 to 0.5 m in
front of the post and from 3.45 to 3.6 m high, is inside of it and shines out. The lamps for a
wall and for water have their origin where they touch the wall, and look along -Y.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import *  # noqa: E402, F403


def post(name, height, lit):
    new = Model(name)
    new.box((-0.16, -0.16, 0), (0.16, 0.16, 0.03), DARK)
    new.turned((0, 0, 0.03), (0, 0, 1), [(0.11, 0), (0.1, 0.25), (0.075, 0.3)], DARK, sides=8)
    new.turned((0, 0, 0), (0, 0, 1), [(0.07, 0.3), (0.066, height * 0.4), (0.06, height * 0.7), (0.055, height - 0.06), (0, height - 0.04)],
               GREEN_PAINT, sides=8)
    # An arm to the front, with a brace below it.
    top = height - 0.02
    new.box((-0.03, -0.1, top - 0.14), (0.03, 0.03, top - 0.08), GREEN_PAINT)
    new.pipe([(0, -0.05, top - 0.55), (0, -0.2, top - 0.3), (0, -0.3, top - 0.18)], 0.016, DARK, sides=5)
    # The hood is open below.
    new.box((-0.15, -0.53, top - 0.02), (0.15, -0.03, top + 0.02), DARK, cut=(1, 2, 1))
    for low, high in (((-0.15, -0.53, top - 0.2), (-0.13, -0.03, top - 0.02)), ((0.13, -0.53, top - 0.2), (0.15, -0.03, top - 0.02)),
                      ((-0.13, -0.53, top - 0.2), (0.13, -0.51, top - 0.02)), ((-0.13, -0.05, top - 0.2), (0.13, -0.03, top - 0.02))):
        new.box(low, high, DARK, skip="Z")
    if lit:
        warm = new.glow("light", WARM, 1.5, base=WARM)
        new.box((-0.12, -0.5, top - 0.17), (0.12, -0.06, top - 0.1), WARM, warm, wear=0, skip="Z")
    new.save(reach=0.35, wear=0.9, grain=2.0)


def cage(new, color, glow, wide, deep):
    """A round lamp behind bars, which looks along -Y from a plate on the wall."""
    new.box((-wide * 1.25, -0.02, -wide * 1.25), (wide * 1.25, 0, wide * 1.25), DARK, skip="Y")
    new.turned((0, -0.02, 0), (0, -1, 0), [(wide * 1.1, 0), (wide * 1.1, deep * 0.3), (wide * 0.9, deep * 0.34)], STEEL, sides=12)
    light = new.glow("light", color, glow, base=color)
    new.turned((0, -0.02, 0), (0, -1, 0), [(wide * 0.86, deep * 0.3), (wide * 0.8, deep * 0.62), (wide * 0.5, deep * 0.86), (0, deep * 0.94)],
               color, light, sides=10, wear=0)
    # The bars: two bows and a ring.
    for turn in (0, 90):
        new.push((0, -0.02, 0), turn, "Y")
        new.pipe([(wide * 1.0 * cos(a), -deep * (0.32 + 0.7 * sin(a)), 0) for a in [i * pi / 8 for i in range(9)]], wide * 0.07, DARK, sides=5, ends=False)
        new.pop()
    new.ring((0, -0.02 - deep * 0.66, 0), (0, 1, 0), wide * 0.86, wide * 0.06, DARK, sides=12, around=5)


def wall():
    new = Model("lamp-wall")
    cage(new, WARM, 1.0, 0.1, 0.2)
    # A shade above it.
    new.box((-0.15, -0.24, 0.125), (0.15, 0, 0.145), GREEN_PAINT)
    # A pipe brings the cable down the wall.
    new.tube((0, -0.02, -0.125), (0, -0.02, -0.4), 0.018, STEEL, sides=6)
    new.save(reach=0.12, floor=None, wear=0.8, grain=6.0)


def water():
    new = Model("lamp-water")
    cage(new, BLUE, 1.5, 0.15, 0.2)
    # Four heavy bolts keep the water out.
    for x in (-0.15, 0.15):
        for z in (-0.15, 0.15):
            new.tube((x, -0.02, z), (x, -0.045, z), 0.022, BRASS, sides=6)
    new.save(reach=0.12, floor=None, wear=1.0, grain=6.0)


post("lamp-post", 5.0, True)
post("lamp-post-dark", 3.62, False)
wall()
water()
