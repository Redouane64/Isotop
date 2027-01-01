# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Redhouane Sobaihi

"""Makes what players use: lever.blend, floor-plate.blend, button.blend and valve-wheel.blend.
Afterwards, import-models turns them into .glb files.

    blender --background --factory-startup --python-exit-code 1 --python examples/last-train/models/controls.py

- The lever stands on the floor, 1.6 m high: a post with a box at the height 1.1 to 1.4, as the
  map draws its levers and buttons on posts, and the handle on top leans to the front, -Y.
- The plate lies on the floor, 1.52 m wide and 6 cm high, with its origin in its middle.
- The button is a box on a wall, with its origin in the middle of its back, and looks along -Y.
- The wheel of a valve lies flat, 0.6 m across, with its origin in the middle of its bottom.
Orange and black say that something moves when they are used.
"""

import sys

sys.dont_write_bytecode = True
from math import cos, pi, sin
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parts import *  # noqa: E402, F403


def lever():
    new = Model("lever")
    new.box((-0.14, -0.14, 0), (0.14, 0.14, 0.04), DARK)
    new.box((-0.06, -0.06, 0.04), (0.06, 0.06, 1.09), STEEL, cut=(1, 1, 3), skip="zZ")
    # The box holds the shape of the map, which players use.
    new.box((-0.16, -0.16, 1.09), (0.16, 0.16, 1.41), ORANGE, cut=(1, 1, 1))
    for turn in range(4):
        new.push(turn=turn * 90)
        new.stripes((-0.16, -0.163, 1.09), (0.32, 0, 0), (0, 0, 0.1), 0.08)
        new.pop()
    # The slot and the handle.
    new.box((-0.025, -0.13, 1.41), (0.025, 0.13, 1.415), BLACK, skip="z", wear=0)
    new.pipe([(0, 0.02, 1.38), (0, -0.04, 1.5), (0, -0.09, 1.57)], 0.018, STEEL, sides=6)
    new.tube((0, -0.075, 1.55), (0, -0.105, 1.6), 0.034, BLACK, sides=8, wear=0.2)
    new.save(reach=0.2, wear=0.8, grain=4.0)


def plate():
    new = Model("floor-plate")
    # A frame with stripes, and the plate that goes down a little higher in the middle.
    new.box((-0.76, -0.76, 0), (0.76, 0.76, 0.045), DARK, skip="z")
    for turn in range(4):
        new.push(turn=turn * 90)
        new.stripes((-0.76, -0.76, 0.047), (1.52, 0, 0), (0, 0.13, 0), 0.13)
        new.pop()
    new.box((-0.62, -0.62, 0.045), (0.62, 0.62, 0.06), STEEL, cut=(4, 4, 1), skip="z")
    # Ribs to stand on.
    for row in range(-4, 5):
        new.box((-0.55, row * 0.13 - 0.015, 0.06), (0.55, row * 0.13 + 0.015, 0.068), DARK, skip="z")
    new.save(reach=0.1, strength=0.5, wear=0.9, grain=3.0)


def button():
    new = Model("button")
    new.box((-0.16, -0.105, -0.16), (0.16, 0, 0.16), DARK, skip="Y")
    new.box((-0.175, -0.02, -0.175), (0.175, 0, 0.175), STEEL, skip="Y")
    for turn in range(4):
        new.push(turn=turn * 90, axis="Y")
        new.stripes((-0.16, -0.108, 0.115), (0.32, 0, 0), (0, 0, 0.045), 0.045)
        new.pop()
    # The big round button glows a little, so that it is found in the dark.
    new.turned((0, -0.105, 0), (0, -1, 0), [(0.105, 0), (0.105, 0.02), (0.09, 0.02)], BLACK, sides=14, wear=0.2)
    cap = new.glow("cap", ORANGE, 0.35, base=ORANGE)
    new.turned((0, -0.105, 0), (0, -1, 0), [(0.085, 0.01), (0.085, 0.045), (0.06, 0.06), (0, 0.065)], ORANGE, cap, sides=14, wear=0)
    # The cable comes from below.
    new.tube((0, -0.03, -0.16), (0, -0.03, -0.42), 0.016, STEEL, sides=6)
    new.save(reach=0.1, floor=None, wear=0.7, grain=6.0)


def wheel():
    new = Model("valve-wheel")
    new.ring((0, 0, 0.05), (0, 0, 1), 0.275, 0.025, ORANGE, sides=18, around=6, wear=0.8)
    for spoke in range(5):
        new.push(turn=spoke * 72)
        new.pipe([(0.05, 0, 0.1), (0.14, 0, 0.055), (0.27, 0, 0.05)], 0.016, ORANGE, sides=5, ends=False)
        new.pop()
    new.turned((0, 0, 0), (0, 0, 1), [(0, 0), (0.078, 0), (0.078, 0.13), (0.05, 0.16), (0, 0.16)], BLACK, sides=10, wear=0.4)
    new.turned((0, 0, 0), (0, 0, 1), [(0.03, 0.16), (0.03, 0.18), (0, 0.18)], BRASS, sides=6, wear=0)
    new.save(reach=0.12, floor=None, wear=1.0, grain=6.0)


lever()
plate()
button()
wheel()
